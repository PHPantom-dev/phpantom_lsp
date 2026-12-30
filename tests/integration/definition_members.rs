use crate::common::{
    create_psr4_workspace, create_test_backend, goto_definition_at, open_php, open_php_at,
};
use tower_lsp_server::gen_lsp_types::*;

#[tokio::test]
async fn member_navigation_keeps_global_and_namespaced_classes_distinct() {
    use crate::common::{definition_locations, position_of, workspace_uri};
    let global = "<?php namespace { class Importer { public static function run(): void {} } }\nnamespace Extra { class Marker {} }\n";
    let local =
        "<?php namespace Client; class Importer { public static function run(): void {} }\n";
    let imported =
        "<?php namespace Library; class Importer { public static function run(): void {} }\n";
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"Client\\":"client/","Library\\":"library/"}}}"#,
        &[
            ("global.php", global),
            ("client/Importer.php", local),
            ("library/Importer.php", imported),
        ],
    );
    for (path, source) in [
        ("global.php", global),
        ("client/Importer.php", local),
        ("library/Importer.php", imported),
    ] {
        backend.update_ast(workspace_uri(&backend, path).as_str(), source);
    }
    let uri = workspace_uri(&backend, "client/caller.php");
    for (imports, receiver, expected_path, expected_source) in [
        ("", "\\Importer", "global.php", global),
        ("use Library\\Importer;", "\\Importer", "global.php", global),
        ("", "Importer", "client/Importer.php", local),
        (
            "use Library\\Importer;",
            "Importer",
            "library/Importer.php",
            imported,
        ),
    ] {
        let source = format!("<?php namespace Client; {imports} {receiver}::run();\n");
        open_php(&backend, &uri, &source).await;
        let at = position_of(&source, "run()");
        let locations =
            definition_locations(goto_definition_at(&backend, &uri, at.line, at.character).await);
        assert_eq!(locations.len(), 1, "{source}: {locations:?}");
        assert_eq!(
            locations[0].uri,
            workspace_uri(&backend, expected_path),
            "{source}"
        );
        assert_eq!(
            locations[0].range.start,
            position_of(expected_source, "run()"),
            "{source}"
        );
    }
}

#[tokio::test]
async fn member_navigation_follows_the_indexed_declaration_of_a_duplicate_class() {
    use crate::common::{definition_locations, position_of, position_of_last, workspace_uri};

    let a = "<?php\nclass Formatter {\n    public static function make() {}\n}\n";
    let b = "<?php\nclass Formatter { public static function other() {} }\nFormatter::other();\n";
    let caller = "<?php\nFormatter::make();\n";
    for order in [[("A.php", a), ("B.php", b)], [("B.php", b), ("A.php", a)]] {
        let (backend, dir) = create_psr4_workspace("{}", &order);
        for (path, text) in order {
            open_php_at(&backend, &dir, path, text).await;
        }
        let external = open_php_at(&backend, &dir, "Caller.php", caller).await;
        let local = workspace_uri(&backend, "B.php");
        for (uri, source, member, expected, declaration) in [
            (&external, caller, "make()", "A.php", a),
            (&local, b, "other()", "B.php", b),
        ] {
            let at = position_of_last(source, member);
            let locations = definition_locations(
                goto_definition_at(&backend, uri, at.line, at.character).await,
            );
            assert_eq!(locations.len(), 1, "{locations:?}");
            assert_eq!(locations[0].uri, workspace_uri(&backend, expected));
            assert_eq!(locations[0].range.start, position_of(declaration, member));
        }
    }
}

#[tokio::test]
async fn global_member_navigation_skips_same_named_class_in_calling_file() {
    use crate::common::{definition_locations, position_of, workspace_uri};
    let global = "<?php class Tag { public static function make(): void {} }\n";
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#,
        &[("Tag.php", global)],
    );
    backend.update_ast(workspace_uri(&backend, "Tag.php").as_str(), global);
    let uri = workspace_uri(&backend, "app/Tag.php");
    let source = "<?php namespace App; class Tag { public static function make(): void { \\Tag::make(); } }\n";
    open_php(&backend, &uri, source).await;
    let at = position_of(source, "make(); }");
    let locations =
        definition_locations(goto_definition_at(&backend, &uri, at.line, at.character).await);
    assert_eq!(locations.len(), 1, "{locations:?}");
    assert_eq!(locations[0].uri, workspace_uri(&backend, "Tag.php"));
    assert_eq!(locations[0].range.start, position_of(global, "make()"));
}

// ─── Member Definition: Class Constants ─────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_class_constant_same_file() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class MyClass {\n",
        "    const MY_CONST = 42;\n",
        "    const OTHER = 'hello';\n",
        "\n",
        "    public function foo(): int {\n",
        "        return self::MY_CONST;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "MY_CONST" in `self::MY_CONST` on line 6
    let result = goto_definition_at(&backend, &uri, 6, 22).await;
    assert!(
        result.is_some(),
        "Should resolve self::MY_CONST to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const MY_CONST is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// `Foo::path` can only read a constant, so a static property of the
/// same name is not what it names, while `Foo::$path` is.
#[tokio::test]
async fn test_goto_definition_class_constant_beside_same_named_property() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    public static string $path = '/tmp';\n",
        "    const path = '/etc';\n",
        "    public function own(): void {\n",
        "        echo self::path;\n",
        "        echo self::$path;\n",
        "    }\n",
        "}\n",
        "echo Config::path;\n",
        "echo Config::$path;\n",
    );

    open_php(&backend, &uri, text).await;

    for (line, character, expected, what) in [
        (5, 21, 3, "self::path"),
        (6, 22, 2, "self::$path"),
        (9, 14, 3, "Config::path"),
        (10, 15, 2, "Config::$path"),
    ] {
        match goto_definition_at(&backend, &uri, line, character).await {
            Some(DefinitionResponse::Definition(Definition::Location(location))) => {
                assert_eq!(location.range.start.line, expected, "{what}");
            }
            other => panic!("{what}: expected a location, got {other:?}"),
        }
    }
}

#[tokio::test]
async fn test_goto_definition_self_const_in_class_level_attribute() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "#[Route(name: self::ROUTE)]\n",
        "class Ctrl {\n",
        "    const ROUTE = 'health-check';\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "ROUTE" in `self::ROUTE` inside the class-level attribute.
    let result = goto_definition_at(&backend, &uri, 1, 22).await;
    assert!(
        result.is_some(),
        "Should resolve self::ROUTE inside a class-level attribute"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 3,
                "const ROUTE is declared on line 3"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_class_constant_via_classname() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Status {\n",
        "    const ACTIVE = 1;\n",
        "    const INACTIVE = 0;\n",
        "}\n",
        "\n",
        "class Service {\n",
        "    public function check(): int {\n",
        "        return Status::ACTIVE;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "ACTIVE" in `Status::ACTIVE` on line 8
    let result = goto_definition_at(&backend, &uri, 8, 24).await;
    assert!(
        result.is_some(),
        "Should resolve Status::ACTIVE to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const ACTIVE is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_class_constant_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Status.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "class Status {\n",
                "    const PENDING = 'pending';\n",
                "    const APPROVED = 'approved';\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///service.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "class OrderService {\n",
        "    public function getDefault(): string {\n",
        "        return Status::PENDING;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "PENDING" in `Status::PENDING` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 25).await;
    assert!(
        result.is_some(),
        "Should resolve cross-file Status::PENDING"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Status.php"),
                "Should point to Status.php, got: {:?}",
                path
            );
            assert_eq!(location.range.start.line, 4, "const PENDING is on line 4");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Array callables ─────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_array_callable_controller_action() {
    // The Laravel route shape: `[Controller::class, 'method']`.  Clicking the
    // method string should jump to the controller method (issue #176).
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class IndexPageController {\n",
        "    public function indexPage() {}\n",
        "}\n",
        "\n",
        "Route::get('/', [IndexPageController::class, 'indexPage']);\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "indexPage" inside the callable array on line 5.
    let char = text.lines().nth(5).unwrap().find("indexPage").unwrap() as u32;

    let result = goto_definition_at(&backend, &uri, 5, char + 1).await;
    assert!(
        result.is_some(),
        "Should resolve [IndexPageController::class, 'indexPage'] to the method"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "indexPage() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Methods ─────────────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_method_via_this() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Logger {\n",
        "    public function info(string $msg): void {}\n",
        "\n",
        "    public function warn(string $msg): void {\n",
        "        $this->info($msg);\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "info" in `$this->info(...)` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $this->info to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "function info is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_static_method_via_classname() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Factory {\n",
        "    public static function create(): self {\n",
        "        return new self();\n",
        "    }\n",
        "}\n",
        "\n",
        "class App {\n",
        "    public function run(): void {\n",
        "        Factory::create();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "create" in `Factory::create()` on line 9
    let result = goto_definition_at(&backend, &uri, 9, 19).await;
    assert!(
        result.is_some(),
        "Should resolve Factory::create to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "function create is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_method_via_self() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Calculator {\n",
        "    public static function add(int $a, int $b): int {\n",
        "        return $a + $b;\n",
        "    }\n",
        "\n",
        "    public static function sum(array $nums): int {\n",
        "        return self::add($nums[0], $nums[1]);\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "add" in `self::add(...)` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 23).await;
    assert!(
        result.is_some(),
        "Should resolve self::add to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "function add is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_method_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Logger.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "class Logger {\n",
                "    public function info(string $msg): void {}\n",
                "    public function error(string $msg): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///service.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "class Service {\n",
        "    public function run(Logger $logger): void {\n",
        "        $logger->error('failed');\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "error" in `$logger->error(...)` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 19).await;
    assert!(result.is_some(), "Should resolve cross-file $logger->error");

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Logger.php"),
                "Should point to Logger.php, got: {:?}",
                path
            );
            assert_eq!(location.range.start.line, 5, "function error is on line 5");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Properties ──────────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_property_via_this() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class User {\n",
        "    public string $name;\n",
        "    public int $age;\n",
        "\n",
        "    public function getName(): string {\n",
        "        return $this->name;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "name" in `$this->name` on line 6
    let result = goto_definition_at(&backend, &uri, 6, 23).await;
    assert!(
        result.is_some(),
        "Should resolve $this->name to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "$name property is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_property_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Config.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "class Config {\n",
                "    public string $dbHost;\n",
                "    public int $dbPort;\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///service.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "class Service {\n",
        "    public function connect(Config $cfg): void {\n",
        "        $host = $cfg->dbHost;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "dbHost" in `$cfg->dbHost` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 24).await;
    assert!(result.is_some(), "Should resolve cross-file $cfg->dbHost");

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Config.php"),
                "Should point to Config.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "$dbHost property is on line 4"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Inherited Members ───────────────────────────────────

#[tokio::test]
async fn test_goto_definition_inherited_method() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/BaseModel.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "class BaseModel {\n",
                "    public function save(): void {}\n",
                "    public function delete(): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///user.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "class User extends BaseModel {\n",
        "    public string $name;\n",
        "\n",
        "    public function update(): void {\n",
        "        $this->save();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "save" in `$this->save()` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 16).await;
    assert!(
        result.is_some(),
        "Should resolve inherited $this->save() to parent class"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/BaseModel.php"),
                "Should point to BaseModel.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "function save is on line 4 of BaseModel.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_inherited_constant_via_parent() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Base {\n",
        "    const VERSION = '1.0';\n",
        "}\n",
        "\n",
        "class Child extends Base {\n",
        "    public function getVersion(): string {\n",
        "        return parent::VERSION;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "VERSION" in `parent::VERSION` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 25).await;
    assert!(
        result.is_some(),
        "Should resolve parent::VERSION to Base class"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const VERSION is declared on line 2 in Base"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Variable Type Inference ─────────────────────────────

#[tokio::test]
async fn test_goto_definition_method_on_new_variable() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Mailer {\n",
        "    public function send(string $to): void {}\n",
        "    public function queue(string $to): void {}\n",
        "}\n",
        "\n",
        "class App {\n",
        "    public function run(): void {\n",
        "        $mailer = new Mailer();\n",
        "        $mailer->send('user@example.com');\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "send" in `$mailer->send(...)` on line 9
    let result = goto_definition_at(&backend, &uri, 9, 18).await;
    assert!(
        result.is_some(),
        "Should resolve $mailer->send via new Mailer() assignment"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "function send is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Chained Access ──────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_chained_property_method() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Connection {\n",
        "    public function query(string $sql): void {}\n",
        "}\n",
        "\n",
        "class Database {\n",
        "    public Connection $conn;\n",
        "\n",
        "    public function run(): void {\n",
        "        $this->conn->query('SELECT 1');\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "query" in `$this->conn->query(...)` on line 9
    let result = goto_definition_at(&backend, &uri, 9, 22).await;
    assert!(
        result.is_some(),
        "Should resolve $this->conn->query via chained property"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "function query is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Promoted Properties ─────────────────────────────────

#[tokio::test]
async fn test_goto_definition_promoted_property() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class User {\n",
        "    public function __construct(\n",
        "        private string $name,\n",
        "        private int $age,\n",
        "    ) {}\n",
        "\n",
        "    public function getName(): string {\n",
        "        return $this->name;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "name" in `$this->name` on line 8
    let result = goto_definition_at(&backend, &uri, 8, 23).await;
    assert!(
        result.is_some(),
        "Should resolve $this->name to promoted property"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 3, "promoted $name is on line 3");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: static:: keyword ────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_constant_via_static() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    const MAX_RETRIES = 3;\n",
        "\n",
        "    public function getMax(): int {\n",
        "        return static::MAX_RETRIES;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "MAX_RETRIES" in `static::MAX_RETRIES` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 24).await;
    assert!(result.is_some(), "Should resolve static::MAX_RETRIES");

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const MAX_RETRIES is on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: use statement + cross-file ──────────────────────────

#[tokio::test]
async fn test_goto_definition_method_cross_file_with_use_statement() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "Lib\\": "lib/"
                }
            }
        }"#,
        &[(
            "lib/Cache.php",
            concat!(
                "<?php\n",
                "namespace Lib;\n",
                "\n",
                "class Cache {\n",
                "    public function get(string $key): mixed {}\n",
                "    public function set(string $key, mixed $val): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///app.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "use Lib\\Cache;\n",
        "\n",
        "class Service {\n",
        "    public function load(Cache $cache): void {\n",
        "        $cache->get('key');\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "get" in `$cache->get(...)` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 17).await;
    assert!(
        result.is_some(),
        "Should resolve $cache->get via use statement"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("lib/Cache.php"),
                "Should point to Cache.php, got: {:?}",
                path
            );
            assert_eq!(location.range.start.line, 4, "function get is on line 4");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: cursor on class name still resolves class ───────────

#[tokio::test]
async fn test_goto_definition_cursor_on_classname_before_double_colon() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Status {\n",
        "    const ACTIVE = 1;\n",
        "}\n",
        "\n",
        "class Service {\n",
        "    public function check(): int {\n",
        "        return Status::ACTIVE;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "Status" (the class name, left side of ::) on line 7
    let result = goto_definition_at(&backend, &uri, 7, 18).await;
    assert!(
        result.is_some(),
        "Cursor on class name before :: should resolve to the class"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 1, "class Status is on line 1");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Property vs Method Disambiguation ──────────────────────────────────────

/// When a class has both a property `$id` and a method `id()`, goto-definition
/// on `$user->id` (no parentheses) should navigate to the *property*, not the
/// method.
#[tokio::test]
async fn test_goto_definition_property_preferred_over_method_without_parens() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    //                                           line
    let text = concat!(
        "<?php\n",                              // 0
        "class User {\n",                       // 1
        "    public int $id;\n",                // 2  ← property declaration
        "    public string $name;\n",           // 3
        "\n",                                   // 4
        "    public function id(): int {\n",    // 5  ← method declaration
        "        return $this->id;\n",          // 6
        "    }\n",                              // 7
        "\n",                                   // 8
        "    public function test(): void {\n", // 9
        "        $user = new User();\n",        // 10
        "        $val = $user->id;\n",          // 11 ← property access (no parens)
        "        $val2 = $user->id();\n",       // 12 ← method call (with parens)
        "    }\n",                              // 13
        "}\n",                                  // 14
    );

    open_php(&backend, &uri, text).await;

    // ── Case 1: `$user->id` (no parens) → should go to the $id property on line 2

    // on "id" in `$user->id`
    let result = goto_definition_at(&backend, &uri, 11, 24).await;
    assert!(
        result.is_some(),
        "Should resolve $user->id to the property declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "$user->id (no parens) should go to the $id property on line 2, not the id() method on line 5"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }

    // ── Case 2: `$user->id()` (with parens) → should go to the id() method on line 5

    // on "id" in `$user->id()`
    let result = goto_definition_at(&backend, &uri, 12, 25).await;
    assert!(
        result.is_some(),
        "Should resolve $user->id() to the method declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 5,
                "$user->id() (with parens) should go to the id() method on line 5, not the $id property on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Same disambiguation but via `$this->` inside the class itself.
#[tokio::test]
async fn test_goto_definition_this_property_vs_method_disambiguation() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                 // 0
        "class Order {\n",                         // 1
        "    public float $total;\n",              // 2  ← property
        "\n",                                      // 3
        "    public function total(): float {\n",  // 4  ← method
        "        return $this->total;\n",          // 5  ← property access
        "    }\n",                                 // 6
        "\n",                                      // 7
        "    public function display(): void {\n", // 8
        "        echo $this->total;\n",            // 9  ← property access
        "        echo $this->total();\n",          // 10 ← method call
        "    }\n",                                 // 11
        "}\n",                                     // 12
    );

    open_php(&backend, &uri, text).await;

    // `$this->total` on line 9 (no parens) → property on line 2

    // on "total" in `$this->total`
    let result = goto_definition_at(&backend, &uri, 9, 23).await;
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "$this->total (no parens) should go to the $total property on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }

    // `$this->total()` on line 10 (with parens) → method on line 4

    // on "total" in `$this->total()`
    let result = goto_definition_at(&backend, &uri, 10, 23).await;
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 4,
                "$this->total() (with parens) should go to the total() method on line 4"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ── @method tag: method name matches a type keyword ─────────────────────────

#[tokio::test]
async fn test_goto_definition_method_tag_name_matches_type_keyword() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///method_string.php").unwrap();
    let text = concat!(
        "<?php\n", // 0
        "/**\n",   // 1
        " * @method static string string(string $key, \\Closure|string|null $default = null)\n", // 2
        " */\n",                      // 3
        "class Config {\n",           // 4
        "}\n",                        // 5
        "\n",                         // 6
        "Config::string('hello');\n", // 7
    );

    open_php(&backend, &uri, text).await;

    // Click on "string" in `Config::string('hello')` on line 7, character 8
    let result = goto_definition_at(&backend, &uri, 7, 10).await;
    assert!(
        result.is_some(),
        "Should resolve Config::string() to the @method tag declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "@method string string(...) is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_method_on_static_call_with_nested_call_arg() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_nested_arg.php").unwrap();
    let text = concat!(
        "<?php\n",                                                                     // 0
        "class Country {}\n",                                                          // 1
        "\n",                                                                          // 2
        "class SettingsProvider {\n",                                                  // 3
        "    public function get(string $key): string { return ''; }\n",               // 4
        "}\n",                                                                         // 5
        "\n",                                                                          // 6
        "class Environment {\n",                                                       // 7
        "    public static function get(Country $env): self { return new self(); }\n", // 8
        "    public function settings(): SettingsProvider { return new SettingsProvider(); }\n", // 9
        "}\n",                                                                       // 10
        "\n",                                                                        // 11
        "class CurrentEnvironment {\n",                                              // 12
        "    public static function country(): Country { return new Country(); }\n", // 13
        "    public static function settings(): SettingsProvider {\n",               // 14
        "        return Environment::get(self::country())->settings();\n",           // 15
        "    }\n",                                                                   // 16
        "}\n",                                                                       // 17
    );

    open_php(&backend, &uri, text).await;

    // Click on "settings" in `Environment::get(self::country())->settings()` on line 15
    // "settings" starts at character 50
    let result = goto_definition_at(&backend, &uri, 15, 52).await;
    assert!(
        result.is_some(),
        "Should resolve ->settings() after Environment::get(self::country()) to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 9,
                "Environment::settings() is declared on line 9"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Regression: member access must not fall through to standalone function ──

/// When the cursor is on `map` in `collect($x)->map(`, go-to-definition
/// must NOT resolve `map` as a standalone function.  If the owning class
/// can be determined, it should jump to `Collection::map()`.  If it
/// cannot (e.g. `collect` isn't indexed), the result should be `None` —
/// never a fallback to a global `map()` function.
///
/// This is the general pattern: any word on the right side of `->`,
/// `?->`, or `::` is a *member name*, not a standalone symbol.
#[tokio::test]
async fn test_goto_definition_member_does_not_fallthrough_to_function() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///fallthrough.php").unwrap();
    // `map` exists both as a method on Collection AND as a standalone
    // function.  Go-to-definition on the `->map` call must resolve to
    // the method, not the function.
    let text = concat!(
        "<?php\n",
        "class Collection {\n",
        "    public function map(callable $cb): static {}\n",
        "    public function values(): static {}\n",
        "}\n",
        "\n",
        "/** @return Collection */\n",
        "function collect($v): Collection { return new Collection(); }\n",
        "\n",
        "/** Standalone map function — must NOT be the target. */\n",
        "function map(array $arr, callable $cb): array { return []; }\n",
        "\n",
        "class Service {\n",
        "    public function run(): void {\n",
        "        $result = collect([])->map(fn ($x) => $x);\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `map` in `collect([])->map(` on line 14
    // Line 14: "        $result = collect([])->map(fn ($x) => $x);\n"
    //                                         ^ cursor on 'm' of 'map'
    let line_text = "        $result = collect([])->map(fn ($x) => $x);";
    let map_col = line_text.find("->map(").unwrap() + 2; // position of 'm'

    let result = goto_definition_at(&backend, &uri, 14, map_col as u32).await;
    match result {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            // Must point to Collection::map on line 2, NOT the standalone
            // `function map(...)` on line 10.
            assert_eq!(
                location.range.start.line, 2,
                "Expected Collection::map on line 2, got line {}",
                location.range.start.line,
            );
        }
        None => {
            // Acceptable: subject resolution couldn't find Collection.
            // The important thing is that we did NOT jump to the
            // standalone `map()` function on line 10.
        }
        other => panic!(
            "Expected Scalar location pointing to Collection::map or None, got: {:?}",
            other
        ),
    }
}

/// When the owning class truly can't be resolved (unknown function in the
/// chain), go-to-definition on the member should return None — not jump
/// to a standalone function with the same name.
#[tokio::test]
async fn test_goto_definition_method_on_enum_returned_by_static_call_forward_ref() {
    // Exact reproduction of user report: class defined BEFORE the enum
    // (forward reference), empty method bodies, no enum cases.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///forward_ref_enum.php").unwrap();
    let text = concat!(
        "<?php\n",                                           // 0
        "final class CurrentEnvironment {\n",                // 1
        "    public static function country(): Country {\n", // 2
        "    }\n",                                           // 3
        "}\n",                                               // 4
        "\n",                                                // 5
        "enum Country: string {\n",                          // 6
        "    public function getName(): string {\n",         // 7
        "    }\n",                                           // 8
        "}\n",                                               // 9
        "\n",                                                // 10
        "CurrentEnvironment::country()->getName();\n",       // 11
    );

    open_php(&backend, &uri, text).await;

    // Click on "getName" in `CurrentEnvironment::country()->getName()` on line 11
    let line_text = "CurrentEnvironment::country()->getName();";
    let col = line_text.find("getName").unwrap();

    let result = goto_definition_at(&backend, &uri, 11, col as u32).await;
    assert!(
        result.is_some(),
        "Should resolve ->getName() on enum Country even when class is defined before enum (forward reference)"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 7,
                "Country::getName() is declared on line 7"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_method_on_enum_returned_by_static_call() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///static_enum_chain.php").unwrap();
    let text = concat!(
        "<?php\n",                                                       // 0
        "enum Country: string {\n",                                      // 1
        "    case DK = 'DK';\n",                                         // 2
        "    public function getName(): string { return 'Denmark'; }\n", // 3
        "}\n",                                                           // 4
        "\n",                                                            // 5
        "final class CurrentEnvironment {\n",                            // 6
        "    public static function country(): Country {\n",             // 7
        "        return Country::DK;\n",                                 // 8
        "    }\n",                                                       // 9
        "}\n",                                                           // 10
        "\n",                                                            // 11
        "CurrentEnvironment::country()->getName();\n",                   // 12
    );

    open_php(&backend, &uri, text).await;

    // Click on "getName" in `CurrentEnvironment::country()->getName()` on line 12
    let line_text = "CurrentEnvironment::country()->getName();";
    let col = line_text.find("getName").unwrap();

    let result = goto_definition_at(&backend, &uri, 12, col as u32).await;
    assert!(
        result.is_some(),
        "Should resolve ->getName() on enum Country returned by static call"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 3,
                "Country::getName() is declared on line 3"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_method_on_enum_returned_by_static_call_cross_file() {
    // Reproduces the real-world bug: the enum (`Country`) lives in a
    // different namespace (`Vendor\Enums`) than the class that returns it
    // (`App\CurrentEnvironment`).  The return type `Country` is only
    // resolvable via the `use Vendor\Enums\Country` in the *source* file,
    // NOT in the caller's file.  This fails if return types are not
    // resolved to FQN at parse time.
    let composer_json = r#"{
        "autoload": {
            "psr-4": {
                "App\\": "src/",
                "Vendor\\Enums\\": "vendor/enums/"
            }
        }
    }"#;

    let country_php = r#"<?php
namespace Vendor\Enums;

enum Country: string {
    case DK = 'DK';

    public function getName(): string {
        return 'Denmark';
    }
}
"#;

    let env_php = r#"<?php
namespace App;

use Vendor\Enums\Country;

final class CurrentEnvironment {
    public static function country(): Country {
        return Country::DK;
    }
}
"#;

    let controller_php = r#"<?php
namespace App\Http;

use App\CurrentEnvironment;

class MyController {
    public function index(): void {
        CurrentEnvironment::country()->getName();
    }
}
"#;

    let (backend, _dir) = create_psr4_workspace(
        composer_json,
        &[
            ("vendor/enums/Country.php", country_php),
            ("src/CurrentEnvironment.php", env_php),
            ("src/Http/MyController.php", controller_php),
        ],
    );

    let controller_uri = {
        let path = _dir.path().join("src/Http/MyController.php");
        Uri::from_file_path(&path).unwrap()
    };

    open_php(&backend, &controller_uri, controller_php).await;

    // Click on "getName" in `CurrentEnvironment::country()->getName()` on line 7
    let line_text = "        CurrentEnvironment::country()->getName();";
    let col = line_text.find("getName").unwrap();

    let result = goto_definition_at(&backend, &controller_uri, 7, col as u32).await;
    assert!(
        result.is_some(),
        "Should resolve ->getName() on enum Country returned by cross-file static call \
         where Country is in a different namespace (Vendor\\Enums) than the returning \
         class (App\\CurrentEnvironment)"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let country_uri = {
                let path = _dir.path().join("vendor/enums/Country.php");
                Uri::from_file_path(&path).unwrap()
            };
            assert_eq!(
                location.uri, country_uri,
                "Should jump to Country.php in the vendor namespace"
            );
            assert_eq!(
                location.range.start.line, 6,
                "Country::getName() is declared on line 6 in Country.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Class constant via `ClassName::CONST` at the top level (outside any class).
/// This mirrors the `example.php` playground where `User::TYPE_ADMIN` is used
/// at file scope, not inside a method body.
#[tokio::test]
async fn test_goto_definition_class_constant_top_level() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///top_level_const.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class User {\n",
        "    public const string TYPE_ADMIN = 'admin';\n",
        "    public const string TYPE_USER = 'user';\n",
        "}\n",
        "\n",
        "User::TYPE_ADMIN;\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "TYPE_ADMIN" in `User::TYPE_ADMIN` on line 6
    let line_text = "User::TYPE_ADMIN;";
    let name_pos = line_text.find("TYPE_ADMIN").unwrap();

    let result = goto_definition_at(&backend, &uri, 6, name_pos as u32).await;
    assert!(
        result.is_some(),
        "Should resolve User::TYPE_ADMIN at top level to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const TYPE_ADMIN is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Inherited constant via `ClassName::CONST` at the top level.
/// The constant is declared in a parent class.
#[tokio::test]
async fn test_goto_definition_inherited_constant_top_level() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///inherited_const_top.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Model {\n",
        "    public const string CONNECTION = 'default';\n",
        "}\n",
        "class User extends Model {\n",
        "}\n",
        "\n",
        "User::CONNECTION;\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "CONNECTION" in `User::CONNECTION` on line 7
    let line_text = "User::CONNECTION;";
    let name_pos = line_text.find("CONNECTION").unwrap();

    let result = goto_definition_at(&backend, &uri, 7, name_pos as u32).await;
    assert!(
        result.is_some(),
        "Should resolve User::CONNECTION (inherited) at top level to Model's declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "const CONNECTION is declared on line 2 in Model"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_static_property_via_classname() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///static_prop.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    public static string $defaultLocale = 'en';\n",
        "    protected static int $timeout = 30;\n",
        "}\n",
        "\n",
        "class Service {\n",
        "    public function run(): void {\n",
        "        $locale = Config::$defaultLocale;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "defaultLocale" in `Config::$defaultLocale` on line 8
    // The `$` is at character 26, so 'd' starts at character 27.
    let result = goto_definition_at(&backend, &uri, 8, 27).await;
    assert!(
        result.is_some(),
        "Should resolve Config::$defaultLocale to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "$defaultLocale is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Static property via `::` accessed from outside the class, cross-file.
#[tokio::test]
async fn test_goto_definition_static_property_via_classname_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Config.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "class Config {\n",
                "    public static string $appName = 'PHPantom';\n",
                "    public static bool $debug = false;\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///consumer.php").unwrap();
    let text = concat!(
        "<?php\n",
        "use App\\Config;\n",
        "class Consumer {\n",
        "    public function run(): void {\n",
        "        $name = Config::$appName;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "appName" in `Config::$appName` on line 4
    let line_text = "        $name = Config::$appName;";
    let dollar_pos = line_text.find("::$appName").unwrap() + 3; // position of '$'
    let name_pos = dollar_pos + 1; // position of 'a' in appName

    let result = goto_definition_at(&backend, &uri, 4, name_pos as u32).await;
    assert!(
        result.is_some(),
        "Should resolve Config::$appName cross-file to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // Should jump to the Config.php file, line 3 (0-indexed)
            assert!(
                location.uri.as_str().contains("Config.php"),
                "Should jump to Config.php, got: {}",
                location.uri
            );
            assert_eq!(
                location.range.start.line, 3,
                "$appName is declared on line 3 of Config.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Static property via `self::$prop` inside the same class.
#[tokio::test]
async fn test_goto_definition_static_property_via_self() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///self_static_prop.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Registry {\n",
        "    private static array $items = [];\n",
        "\n",
        "    public static function count(): int {\n",
        "        return count(self::$items);\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "items" in `self::$items` on line 5
    let line_text = "        return count(self::$items);";
    let dollar_pos = line_text.find("::$items").unwrap() + 3;
    let name_pos = dollar_pos + 1; // 'i' in items

    let result = goto_definition_at(&backend, &uri, 5, name_pos as u32).await;
    assert!(
        result.is_some(),
        "Should resolve self::$items to its declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 2, "$items is declared on line 2");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Unresolvable Members ────────────────────────────────

#[tokio::test]
async fn test_goto_definition_unresolvable_member_returns_none() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///unresolvable.php").unwrap();
    let text = concat!(
        "<?php\n",
        "/** Standalone values function — must NOT be the target. */\n",
        "function values(): array { return []; }\n",
        "\n",
        "class Service {\n",
        "    public function run(): void {\n",
        "        unknown_function()->values();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `values` in `unknown_function()->values()` on line 6
    let line_text = "        unknown_function()->values();";
    let val_col = line_text.find("->values(").unwrap() + 2; // position of 'v'

    let result = goto_definition_at(&backend, &uri, 6, val_col as u32).await;
    // Must be None — we must NOT fall through to the standalone `values()`.
    assert!(
        result.is_none(),
        "Expected None when owning class is unresolvable, but got: {:?}. \
         This means the member name fell through to standalone function lookup.",
        result,
    );
}

// ─── Short-Name Collision: Child & Parent Share Same Simple Name ────────────

#[tokio::test]
async fn test_goto_definition_inherited_method_same_short_name() {
    // Reproduces issue #41: when a child class and its parent share the
    // same short name (e.g. App\Console\Kernel extends
    // Illuminate\Foundation\Console\Kernel), go-to-definition on an
    // inherited member should jump to the parent file, not get confused
    // by the child's matching short name.
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/",
                    "Framework\\": "vendor/framework/src/"
                }
            }
        }"#,
        &[(
            "vendor/framework/src/Console/Kernel.php",
            concat!(
                "<?php\n",
                "namespace Framework\\Console;\n",
                "\n",
                "class Kernel {\n",
                "    protected function load(string $path): void {}\n",
                "    protected function commands(): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///app_kernel.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App\\Console;\n",
        "\n",
        "use Framework\\Console\\Kernel as ConsoleKernel;\n",
        "\n",
        "class Kernel extends ConsoleKernel {\n",
        "    protected function commands(): void {\n",
        "        $this->load('routes');\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "load" in `$this->load('routes')` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 16).await;
    assert!(
        result.is_some(),
        "Should resolve inherited $this->load() to parent Framework\\Console\\Kernel"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("vendor/framework/src/Console/Kernel.php"),
                "Should point to Framework\\Console\\Kernel.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "function load is on line 4 of Framework\\Console\\Kernel.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_inherited_method_same_short_name_no_alias() {
    // Variant of #41 without a use-alias: parent is referenced by its
    // FQN directly in the extends clause.
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/",
                    "Vendor\\": "vendor/src/"
                }
            }
        }"#,
        &[(
            "vendor/src/Kernel.php",
            concat!(
                "<?php\n",
                "namespace Vendor;\n",
                "\n",
                "class Kernel {\n",
                "    public function bootstrap(): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///app_kernel2.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "class Kernel extends \\Vendor\\Kernel {\n",
        "    public function run(): void {\n",
        "        $this->bootstrap();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "bootstrap" in `$this->bootstrap()` on line 5
    let result = goto_definition_at(&backend, &uri, 5, 16).await;
    assert!(
        result.is_some(),
        "Should resolve inherited $this->bootstrap() to parent Vendor\\Kernel"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("vendor/src/Kernel.php"),
                "Should point to Vendor\\Kernel.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "function bootstrap is on line 4 of Vendor\\Kernel.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_own_method_same_short_name_as_parent() {
    // When the child overrides the method, go-to-definition should still
    // find the child's own declaration even though a parent with the same
    // short name exists.
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/",
                    "Framework\\": "vendor/framework/src/"
                }
            }
        }"#,
        &[(
            "vendor/framework/src/Console/Kernel.php",
            concat!(
                "<?php\n",
                "namespace Framework\\Console;\n",
                "\n",
                "class Kernel {\n",
                "    protected function commands(): void {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///app_kernel3.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App\\Console;\n",
        "\n",
        "use Framework\\Console\\Kernel as ConsoleKernel;\n",
        "\n",
        "class Kernel extends ConsoleKernel {\n",
        "    protected function commands(): void {\n",
        "        // overridden\n",
        "    }\n",
        "\n",
        "    public function run(): void {\n",
        "        $this->commands();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "commands" in `$this->commands()` on line 11
    let result = goto_definition_at(&backend, &uri, 11, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $this->commands() to the child's own override"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // The child overrides commands(), so it should point to the
            // current file, not the parent.
            assert_eq!(
                location.uri.as_str(),
                uri.as_str(),
                "Should point to current file (child override)"
            );
            assert_eq!(
                location.range.start.line, 6,
                "function commands is on line 6 of child Kernel"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── GTD self-reference suppression ─────────────────────────────────────────

/// Ctrl+Click on a method name at its own declaration site should return
/// self-location so editors can fall back to Find References.
#[tokio::test]
async fn test_goto_definition_method_declaration_returns_self_location() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///self_ref_method.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class GtdSelfRef {\n",
        "    public function paramTypes(string $item): void {\n",
        "        echo $item;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "paramTypes" in the declaration `public function paramTypes(`
    // on line 2, starting at character 20.
    let result = goto_definition_at(&backend, &uri, 2, 25).await;
    match result {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 2, "should point back to line 2");
        }
        other => panic!("Expected self-location Scalar, got: {other:?}"),
    }
}

/// Ctrl+Click on a class name at its own declaration site returns the
/// self-location when the class has no usages, so editors can fall back
/// to Find References.  (When there are usages, they are returned
/// directly — see `test_goto_definition_interface_declaration_returns_own_location`.)
#[tokio::test]
async fn test_goto_definition_class_declaration_returns_self_location() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///self_ref_class.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class MyUniqueTestClass {\n",
        "    public function foo(): void {}\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "MyUniqueTestClass" in `class MyUniqueTestClass {` on line 1.
    let result = goto_definition_at(&backend, &uri, 1, 10).await;
    match result {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 1, "should point back to line 1");
        }
        other => panic!("Expected self-location Scalar, got: {other:?}"),
    }
}

/// Regression for github #389: Ctrl+Click on a class name at its own
/// declaration site returns the self-location even when the class
/// extends a parent.  Jumping to the parent made usages unreachable
/// for any subclass: editors only fall back to Find References when
/// the returned location equals the cursor position.  The `extends`
/// clause is the place that navigates to the parent.
#[tokio::test]
async fn test_goto_definition_subclass_declaration_returns_self_location() {
    let (backend, dir) = create_psr4_workspace(
        r#"{
            "autoload": { "psr-4": { "App\\": "src/" } }
        }"#,
        &[
            (
                "src/ServiceEntityRepository.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "class ServiceEntityRepository {}\n",
                ),
            ),
            (
                "src/UserRepository.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "class UserRepository extends ServiceEntityRepository {}\n",
                ),
            ),
        ],
    );

    let repo_path = dir.path().join("src/UserRepository.php");
    let repo_uri = Uri::from_file_path(&repo_path).unwrap();
    let repo_content = std::fs::read_to_string(&repo_path).unwrap();

    open_php(&backend, &repo_uri, &repo_content).await;

    // Click on "UserRepository" in `class UserRepository extends ...`
    // on line 2.
    let result = goto_definition_at(&backend, &repo_uri, 2, 10).await;
    let locations = match result {
        Some(DefinitionResponse::Definition(Definition::LocationList(locs))) => locs,
        Some(DefinitionResponse::Definition(Definition::Location(loc))) => vec![loc],
        other => panic!("Expected self-location, got: {other:?}"),
    };
    assert_eq!(locations.len(), 1, "should return exactly one location");
    assert_eq!(
        locations[0].uri, repo_uri,
        "should return the subclass declaration's own location, not the parent class"
    );
    assert_eq!(
        locations[0].range.start.line, 2,
        "should point back to the declaration line"
    );
}

/// Regression for github #125: "Declaration or Usages" (PHPStorm's
/// CMD+B) on an interface declaration should surface the classes that
/// implement it.  PHPStorm issues `textDocument/definition` and simply
/// navigates to the returned location, so we must return the usages
/// directly rather than the self-location.
#[tokio::test]
async fn test_goto_definition_interface_declaration_returns_own_location() {
    let (backend, dir) = create_psr4_workspace(
        r#"{
            "autoload": { "psr-4": { "Test\\": "src/" } }
        }"#,
        &[
            (
                "src/EventListenerInterface.php",
                concat!(
                    "<?php\n",
                    "namespace Test;\n",
                    "interface EventListenerInterface\n",
                    "{\n",
                    "    public function implementedEvents(): array;\n",
                    "}\n",
                ),
            ),
            (
                "src/Test.php",
                concat!(
                    "<?php\n",
                    "namespace Test;\n",
                    "class Test implements EventListenerInterface\n",
                    "{\n",
                    "    public function implementedEvents(): array { return []; }\n",
                    "}\n",
                ),
            ),
        ],
    );

    let iface_path = dir.path().join("src/EventListenerInterface.php");
    let iface_uri = Uri::from_file_path(&iface_path).unwrap();
    let iface_content = std::fs::read_to_string(&iface_path).unwrap();

    open_php(&backend, &iface_uri, &iface_content).await;

    let result = goto_definition_at(&backend, &iface_uri, 2, 12).await;
    let locations = match result {
        Some(DefinitionResponse::Definition(Definition::LocationList(locs))) => locs,
        Some(DefinitionResponse::Definition(Definition::Location(loc))) => vec![loc],
        other => panic!("Expected own location, got: {other:?}"),
    };

    assert_eq!(locations.len(), 1, "should return exactly one location");
    assert_eq!(
        locations[0].uri, iface_uri,
        "should return the declaration's own location so the editor can offer Find References"
    );
}

/// Ctrl+Click on a constant name inside its own `define()` call returns
/// that declaration's own location, the way every other declaration site
/// does, so the editor can offer Find References from there.
#[tokio::test]
async fn test_goto_definition_define_constant_at_definition_returns_own_location() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///self_ref_define.php").unwrap();
    let text = concat!(
        "<?php\n",
        "define('APP_VERSION', '1.0.0');\n",
        "\n",
        "echo APP_VERSION;\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "APP_VERSION" inside `define('APP_VERSION', ...)` on line 1.
    // The constant name starts at character 8 (after `define('`).
    let result = goto_definition_at(&backend, &uri, 1, 12).await;
    let locations = match result {
        Some(DefinitionResponse::Definition(Definition::LocationList(locs))) => locs,
        Some(DefinitionResponse::Definition(Definition::Location(loc))) => vec![loc],
        other => panic!("Expected the declaration's own location, got: {other:?}"),
    };
    assert_eq!(
        locations.len(),
        1,
        "should return exactly one location, got: {locations:?}"
    );
    assert_eq!(
        locations[0].range.start,
        Position {
            line: 1,
            character: 8,
        },
        "the declaration is the name inside the quotes, not the `define` call, got: {:?}",
        locations[0].range
    );

    // Verify that clicking on the *usage* of APP_VERSION still works.
    let usage_result = goto_definition_at(&backend, &uri, 3, 7).await;
    assert!(
        usage_result.is_some(),
        "GTD on a constant usage should still resolve to the define() call"
    );
}

// ─── Member Definition: Array Function Results ──────────────────────────────

/// GTD on `$last->write()` where `$last = array_pop($pens)` and
/// `$pens = $this->getPens()` (same file, no namespaces).
#[tokio::test]
async fn test_goto_definition_method_on_array_pop_same_file() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///array_pop_gtd.php").unwrap();
    let text = concat!(
        "<?php\n",                                               // 0
        "class Pen {\n",                                         // 1
        "    public function write(): void {}\n",                // 2
        "}\n",                                                   // 3
        "class Holder {\n",                                      // 4
        "    /** @return list<Pen> */\n",                        // 5
        "    public function getPens(): array { return []; }\n", // 6
        "    public function test(): void {\n",                  // 7
        "        $pens = $this->getPens();\n",                   // 8
        "        $last = array_pop($pens);\n",                   // 9
        "        $last->write();\n",                             // 10
        "    }\n",                                               // 11
        "}\n",                                                   // 12
    );

    open_php(&backend, &uri, text).await;

    // Click on "write" in `$last->write()` on line 10
    let result = goto_definition_at(&backend, &uri, 10, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $last->write() via array_pop + $this->getPens()"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "write() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// GTD on `$last->write()` where `$last = array_pop($pens)` and
/// `$pens = $src->roster()` — `$src` is a variable (not `$this`),
/// and classes live in a namespace across files.
#[tokio::test]
async fn test_goto_definition_method_on_array_pop_var_method_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "Demo\\": "src/"
                }
            }
        }"#,
        &[
            (
                "src/Pen.php",
                concat!(
                    "<?php\n",
                    "namespace Demo;\n",
                    "\n",
                    "class Pen {\n",
                    "    public function write(): void {}\n",
                    "}\n",
                ),
            ),
            (
                "src/Source.php",
                concat!(
                    "<?php\n",
                    "namespace Demo;\n",
                    "\n",
                    "class Source {\n",
                    "    /** @return list<Pen> */\n",
                    "    public function roster(): array { return []; }\n",
                    "}\n",
                ),
            ),
        ],
    );

    let uri = Uri::parse("file:///consumer.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "namespace Demo;\n",                              // 1
        "\n",                                             // 2
        "class Consumer {\n",                             // 3
        "    public function run(Source $src): void {\n", // 4
        "        $pens = $src->roster();\n",              // 5
        "        $last = array_pop($pens);\n",            // 6
        "        $last->write();\n",                      // 7
        "    }\n",                                        // 8
        "}\n",                                            // 9
    );

    open_php(&backend, &uri, text).await;

    // Click on "write" in `$last->write()` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $last->write() via array_pop + $src->roster() cross-file"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Pen.php"),
                "Should point to Pen.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "write() is declared on line 4 of Pen.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// GTD on `$last->write()` where `$last = array_pop($pens)`,
/// `$pens = $src->roster()`, and the consumer lives in a *different*
/// namespace from Source/Pen and uses an explicit `use` import.
#[tokio::test]
async fn test_goto_definition_method_on_array_pop_different_namespace() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "Demo\\": "src/Demo/",
                    "App\\": "src/App/"
                }
            }
        }"#,
        &[
            (
                "src/Demo/Pen.php",
                concat!(
                    "<?php\n",
                    "namespace Demo;\n",
                    "\n",
                    "class Pen {\n",
                    "    public function write(): void {}\n",
                    "}\n",
                ),
            ),
            (
                "src/Demo/Source.php",
                concat!(
                    "<?php\n",
                    "namespace Demo;\n",
                    "\n",
                    "class Source {\n",
                    "    /** @return list<Pen> */\n",
                    "    public function roster(): array { return []; }\n",
                    "}\n",
                ),
            ),
        ],
    );

    let uri = Uri::parse("file:///consumer.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "namespace App;\n",                               // 1
        "\n",                                             // 2
        "use Demo\\Source;\n",                            // 3
        "\n",                                             // 4
        "class Consumer {\n",                             // 5
        "    public function run(Source $src): void {\n", // 6
        "        $pens = $src->roster();\n",              // 7
        "        $last = array_pop($pens);\n",            // 8
        "        $last->write();\n",                      // 9
        "    }\n",                                        // 10
        "}\n",                                            // 11
    );

    open_php(&backend, &uri, text).await;

    // Click on "write" in `$last->write()` on line 9
    let result = goto_definition_at(&backend, &uri, 9, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $last->write() via array_pop + $src->roster() across namespaces"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Demo/Pen.php"),
                "Should point to Demo/Pen.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "write() is declared on line 4 of Pen.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Member Definition: Generator Yield Inference ───────────────────────────

/// GTD on `$user->getEmail()` where `$user` is inferred from generator
/// yield type `@return \Generator<int, User>` (same file, method body).
#[tokio::test]
async fn test_goto_definition_method_on_generator_yield_variable() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///gen_yield_gtd.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "class User {\n",                                 // 1
        "    public string $name;\n",                     // 2
        "    public function getEmail(): string {}\n",    // 3
        "}\n",                                            // 4
        "class UserRepository {\n",                       // 5
        "    /** @return \\Generator<int, User> */\n",    // 6
        "    public function findAll(): \\Generator {\n", // 7
        "        yield $user;\n",                         // 8
        "        $user->getEmail();\n",                   // 9
        "    }\n",                                        // 10
        "}\n",                                            // 11
    );

    open_php(&backend, &uri, text).await;

    // Click on "getEmail" in `$user->getEmail()` on line 9
    let result = goto_definition_at(&backend, &uri, 9, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $user->getEmail() via generator yield type inference"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 3,
                "getEmail() is declared on line 3"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// GTD on `$product->title` where `$product` is inferred from a
/// key-value yield: `yield 0 => $product` with
/// `@return \Generator<int, Product>`.
#[tokio::test]
async fn test_goto_definition_property_on_generator_yield_pair_variable() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///gen_yield_pair_gtd.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "class Product {\n",                              // 1
        "    public string $title;\n",                    // 2
        "}\n",                                            // 3
        "class ProductLoader {\n",                        // 4
        "    /** @return \\Generator<int, Product> */\n", // 5
        "    public function loadAll(): \\Generator {\n", // 6
        "        yield 0 => $product;\n",                 // 7
        "        $product->title;\n",                     // 8
        "    }\n",                                        // 9
        "}\n",                                            // 10
    );

    open_php(&backend, &uri, text).await;

    // Click on "title" in `$product->title` on line 8
    let result = goto_definition_at(&backend, &uri, 8, 20).await;
    assert!(
        result.is_some(),
        "Should resolve $product->title via generator yield pair type inference"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(location.range.start.line, 2, "$title is declared on line 2");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// GTD on `$customer->name` where `$customer` is inferred from a
/// top-level generator function (not a method).
#[tokio::test]
async fn test_goto_definition_method_on_generator_yield_top_level_function() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///gen_yield_toplevel_gtd.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // 0
        "class Customer {\n",                            // 1
        "    public string $name;\n",                    // 2
        "    public function greet(): string {}\n",      // 3
        "}\n",                                           // 4
        "/** @return \\Generator<int, Customer> */\n",   // 5
        "function generateCustomers(): \\Generator {\n", // 6
        "    yield $customer;\n",                        // 7
        "    $customer->greet();\n",                     // 8
        "}\n",                                           // 9
    );

    open_php(&backend, &uri, text).await;

    // Click on "greet" in `$customer->greet()` on line 8
    let result = goto_definition_at(&backend, &uri, 8, 17).await;
    assert!(
        result.is_some(),
        "Should resolve $customer->greet() via generator yield inference in top-level function"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 3,
                "greet() is declared on line 3"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// GTD on `$user->getEmail()` where `$user` is inferred from generator
/// yield type and User is defined in another file via PSR-4.
#[tokio::test]
async fn test_goto_definition_method_on_generator_yield_cross_file() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/User.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "class User {\n",
                "    public function getEmail(): string {}\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///repo.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "namespace App;\n",                               // 1
        "\n",                                             // 2
        "class UserRepository {\n",                       // 3
        "    /** @return \\Generator<int, User> */\n",    // 4
        "    public function findAll(): \\Generator {\n", // 5
        "        yield $user;\n",                         // 6
        "        $user->getEmail();\n",                   // 7
        "    }\n",                                        // 8
        "}\n",                                            // 9
    );

    open_php(&backend, &uri, text).await;

    // Click on "getEmail" in `$user->getEmail()` on line 7
    let result = goto_definition_at(&backend, &uri, 7, 16).await;
    assert!(
        result.is_some(),
        "Should resolve $user->getEmail() via generator yield inference cross-file"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/User.php"),
                "Should point to User.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "getEmail() is declared on line 4 of User.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Trait Use Alias / Insteadof Go-To-Definition ───────────────────────────

/// Clicking on the alias name in `method as alias` should jump to the
/// original method definition in the trait.
#[tokio::test]
async fn test_goto_definition_trait_alias_name_jumps_to_original_method() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Notifiable {\n",
        "    public function routeNotificationFor(): mixed { return null; }\n",
        "}\n",
        "class User {\n",
        "    use Notifiable {\n",
        "        routeNotificationFor as _routeNotificationFor;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `_routeNotificationFor` (the alias name) on line 6
    let alias_col = text
        .lines()
        .nth(6)
        .unwrap()
        .find("_routeNotificationFor")
        .unwrap();

    let result = goto_definition_at(&backend, &uri, 6, alias_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve trait alias _routeNotificationFor to the original method"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // routeNotificationFor is declared on line 2 of the trait
            assert_eq!(
                location.range.start.line, 2,
                "Should point to routeNotificationFor in Notifiable trait (line 2)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// An alias of a method the used trait gets from another trait, or has
/// already renamed, goes to the declaration, not to the class's own method
/// of the original name.
#[tokio::test]
async fn test_goto_definition_alias_of_nested_trait_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///nested_trait_alias.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Getter {\n",
        "    public function get(): string { return ''; }\n",
        "}\n",
        "trait Middle { use Getter { get as first; } }\n",
        "class User {\n",
        "    use Middle { get as plain; Middle::get as named; first as second; }\n",
        "    public function get(): string {\n",
        "        $this->plain();\n",
        "        $this->named();\n",
        "        $this->second();\n",
        "    }\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    for line in 8..=10 {
        match goto_definition_at(&backend, &uri, line, 16).await {
            Some(DefinitionResponse::Definition(Definition::Location(location))) => {
                assert_eq!(location.range.start.line, 2, "call on line {line}");
            }
            other => panic!("Expected a location for line {line}, got: {other:?}"),
        }
    }
}

/// Clicking on the original method name in `method as alias` should jump to
/// the method definition in the trait.
#[tokio::test]
async fn test_goto_definition_trait_alias_original_method_reference() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_orig.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Notifiable {\n",
        "    public function routeNotificationFor(): mixed { return null; }\n",
        "}\n",
        "class User {\n",
        "    use Notifiable {\n",
        "        routeNotificationFor as _routeNotificationFor;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `routeNotificationFor` (the original method name) on line 6
    let method_col = text
        .lines()
        .nth(6)
        .unwrap()
        .find("routeNotificationFor")
        .unwrap();

    let result = goto_definition_at(&backend, &uri, 6, method_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve original method name routeNotificationFor in alias declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "Should point to routeNotificationFor in Notifiable trait (line 2)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on the qualified method name in `Trait::method as alias` should
/// jump to the method definition in the specified trait.
#[tokio::test]
async fn test_goto_definition_trait_alias_qualified_method_reference() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_qual.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait TraitA {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "trait TraitB {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "class Widget {\n",
        "    use TraitA, TraitB {\n",
        "        TraitA::shared insteadof TraitB;\n",
        "        TraitB::shared as sharedFromB;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `shared` in `TraitB::shared as sharedFromB` on line 10
    let line10 = text.lines().nth(10).unwrap();
    let shared_col = line10.find("shared").unwrap();

    let result = goto_definition_at(&backend, &uri, 10, shared_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve TraitB::shared in alias declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // TraitB::shared is declared on line 5
            assert_eq!(
                location.range.start.line, 5,
                "Should point to shared() in TraitB (line 5)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on a trait name in `Trait::method insteadof OtherTrait` should
/// navigate to the trait definition.
#[tokio::test]
async fn test_goto_definition_trait_name_in_insteadof() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_insteadof.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait TraitA {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "trait TraitB {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "class Widget {\n",
        "    use TraitA, TraitB {\n",
        "        TraitA::shared insteadof TraitB;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `TraitB` in `insteadof TraitB` on line 9
    let line9 = text.lines().nth(9).unwrap();
    let insteadof_trait_col = line9.rfind("TraitB").unwrap();

    let result = goto_definition_at(&backend, &uri, 9, insteadof_trait_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve TraitB in insteadof to the trait definition"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // TraitB is declared on line 4
            assert_eq!(
                location.range.start.line, 4,
                "Should point to TraitB declaration (line 4)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on a method name in `Trait::method insteadof OtherTrait` should
/// jump to the method definition in the specified trait.
#[tokio::test]
async fn test_goto_definition_method_in_insteadof() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_insteadof_method.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait TraitA {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "trait TraitB {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "class Widget {\n",
        "    use TraitA, TraitB {\n",
        "        TraitA::shared insteadof TraitB;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `shared` in `TraitA::shared insteadof` on line 9
    let line9 = text.lines().nth(9).unwrap();
    let shared_col = line9.find("shared").unwrap();

    let result = goto_definition_at(&backend, &uri, 9, shared_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve method name in insteadof declaration"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // TraitA::shared is declared on line 2
            assert_eq!(
                location.range.start.line, 2,
                "Should point to shared() in TraitA (line 2)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on a trait name in `Trait::method as alias` should navigate
/// to the trait definition.
#[tokio::test]
async fn test_goto_definition_trait_name_in_alias_adaptation() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_traitname.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait TraitA {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "trait TraitB {\n",
        "    public function shared(): void {}\n",
        "}\n",
        "class Widget {\n",
        "    use TraitA, TraitB {\n",
        "        TraitA::shared insteadof TraitB;\n",
        "        TraitB::shared as sharedFromB;\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `TraitB` in `TraitB::shared as sharedFromB` on line 10
    let line10 = text.lines().nth(10).unwrap();
    let trait_col = line10.find("TraitB").unwrap();

    let result = goto_definition_at(&backend, &uri, 10, trait_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve TraitB name in alias adaptation to its definition"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // TraitB is declared on line 4
            assert_eq!(
                location.range.start.line, 4,
                "Should point to TraitB declaration (line 4)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Cross-file: clicking on a trait alias name should jump to the method
/// definition in the trait source file.
#[tokio::test]
async fn test_goto_definition_trait_alias_cross_file() {
    let trait_php = concat!(
        "<?php\n",
        "namespace App;\n",
        "trait HasNotifications {\n",
        "    public function routeNotificationFor(): mixed { return null; }\n",
        "}\n",
    );
    let class_php = concat!(
        "<?php\n",
        "namespace App;\n",
        "class User {\n",
        "    use HasNotifications {\n",
        "        routeNotificationFor as _routeNotificationFor;\n",
        "    }\n",
        "}\n",
    );

    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[
            ("src/HasNotifications.php", trait_php),
            ("src/User.php", class_php),
        ],
    );

    let class_uri = Uri::from_file_path(_dir.path().join("src/User.php")).unwrap();
    open_php(&backend, &class_uri, class_php).await;

    let trait_uri = Uri::from_file_path(_dir.path().join("src/HasNotifications.php")).unwrap();
    open_php(&backend, &trait_uri, trait_php).await;

    // Click on `_routeNotificationFor` (alias) on line 4 of User.php
    let alias_col = class_php
        .lines()
        .nth(4)
        .unwrap()
        .find("_routeNotificationFor")
        .unwrap();

    let result = goto_definition_at(&backend, &class_uri, 4, alias_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve cross-file trait alias _routeNotificationFor"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("HasNotifications.php"),
                "Should point to HasNotifications.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 3,
                "routeNotificationFor is declared on line 3 of HasNotifications.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// When a class uses a trait with `foo as __foo` AND also declares its own
/// `foo()`, clicking `$this->__foo()` should jump to the trait's `foo()`
/// method, not the class's own `foo()`.
#[tokio::test]
async fn test_goto_definition_trait_alias_when_class_overrides_original_method() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_override.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Foo {\n",
        "    public function foo(): string { return 'foo'; }\n",
        "}\n",
        "class User {\n",
        "    use Foo {\n",
        "        foo as __foo;\n",
        "    }\n",
        "    public function foo(): string {\n",
        "        return $this->__foo() . 'bar';\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `__foo` in `$this->__foo()` on line 9
    let line9 = text.lines().nth(9).unwrap();
    let alias_col = line9.find("__foo").unwrap();

    let result = goto_definition_at(&backend, &uri, 9, alias_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve $this->__foo() to the trait's foo() method"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // Foo::foo() is declared on line 2 (the trait method)
            assert_eq!(
                location.range.start.line, 2,
                "Should point to foo() in trait Foo (line 2), not User::foo() (line 8)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on the alias name in `foo as __foo` when the class also
/// declares its own `foo()` should jump to the trait's `foo()` method.
#[tokio::test]
async fn test_goto_definition_trait_alias_decl_when_class_overrides_original_method() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_decl_override.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Foo {\n",
        "    public function foo(): string { return 'foo'; }\n",
        "}\n",
        "class User {\n",
        "    use Foo {\n",
        "        foo as __foo;\n",
        "    }\n",
        "    public function foo(): string {\n",
        "        return $this->__foo() . 'bar';\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `__foo` in `foo as __foo;` on line 6
    let line6 = text.lines().nth(6).unwrap();
    let alias_col = line6.find("__foo").unwrap();

    let result = goto_definition_at(&backend, &uri, 6, alias_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve alias __foo in trait use block to the trait's foo()"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // Foo::foo() is declared on line 2
            assert_eq!(
                location.range.start.line, 2,
                "Should point to foo() in trait Foo (line 2), not User::foo() (line 8)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Clicking on the original method name `foo` in `foo as __foo` should
/// jump to the trait's `foo()` method even when the class overrides it.
#[tokio::test]
async fn test_goto_definition_trait_alias_original_name_when_class_overrides() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///trait_alias_orig_override.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Foo {\n",
        "    public function foo(): string { return 'foo'; }\n",
        "}\n",
        "class User {\n",
        "    use Foo {\n",
        "        foo as __foo;\n",
        "    }\n",
        "    public function foo(): string {\n",
        "        return $this->__foo() . 'bar';\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on `foo` (the original method name) in `foo as __foo;` on line 6
    let line6 = text.lines().nth(6).unwrap();
    let foo_col = line6.find("foo").unwrap();

    let result = goto_definition_at(&backend, &uri, 6, foo_col as u32 + 1).await;
    assert!(
        result.is_some(),
        "Should resolve original method name foo in alias adaptation"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            // Foo::foo() is declared on line 2
            assert_eq!(
                location.range.start.line, 2,
                "Should point to foo() in trait Foo (line 2), not User::foo() (line 8)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── @see Tag GTD in Floating Docblocks ─────────────────────────────────────

#[tokio::test]
async fn test_goto_definition_see_tag_in_array_no_namespace() {
    // Regression: @see tags in floating docblocks (e.g. inside array
    // literals, in files without a namespace) were not parsed because
    // the docblock wasn't attached to any AST node.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_see_array.php").unwrap();
    // Line 0: <?php
    // Line 1: class SupervisorOptions {
    // Line 2:     public int $balanceCooldown = 3;
    // Line 3: }
    // Line 4: $defaults = [
    // Line 5:     'balanceCooldown' => 3, /** @see SupervisorOptions::$balanceCooldown */
    // Line 6: ];
    let text = concat!(
        "<?php\n",
        "class SupervisorOptions {\n",
        "    public int $balanceCooldown = 3;\n",
        "}\n",
        "$defaults = [\n",
        "    'balanceCooldown' => 3, /** @see SupervisorOptions::$balanceCooldown */\n",
        "];\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "SupervisorOptions" in the @see tag (line 5)

    // within "SupervisorOptions"
    let result = goto_definition_at(&backend, &uri, 5, 40).await;
    assert!(
        result.is_some(),
        "Should resolve @see class reference in floating docblock inside array literal"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 1,
                "SupervisorOptions is defined on line 1"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }

    // Click on "$balanceCooldown" in the @see tag (line 5)

    // within "$balanceCooldown"
    let result = goto_definition_at(&backend, &uri, 5, 62).await;
    assert!(
        result.is_some(),
        "Should resolve @see member reference in floating docblock inside array literal"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "$balanceCooldown property is defined on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_see_tag_inline_in_expression() {
    // A floating /** @see ... */ after an expression statement, not
    // attached to any class or function.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_see_inline.php").unwrap();
    // Line 0: <?php
    // Line 1: class Config {
    // Line 2:     public string $timeout = '30';
    // Line 3: }
    // Line 4:
    // Line 5: $timeout = 30; /** @see Config::$timeout */
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    public string $timeout = '30';\n",
        "}\n",
        "\n",
        "$timeout = 30; /** @see Config::$timeout */\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "Config" in the @see tag (line 5)

    // within "Config"
    let result = goto_definition_at(&backend, &uri, 5, 25).await;
    assert!(
        result.is_some(),
        "Should resolve @see class reference in trailing docblock after expression"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.range.start.line, 1, "Config is defined on line 1");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// A plain comment is not a docblock, so a tag in one names nothing.
#[tokio::test]
async fn test_goto_definition_tag_in_line_comment_names_nothing() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_tag_line_comment.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Config {\n",
        "    public function load(): void {}\n",
        "}\n",
        "function f(): void {\n",
        "    // @see Config::load()\n",
        "    // @link Config::load()\n",
        "    /** @see Config::load() */\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    for (line, class, method) in [(5, 13, 21), (6, 14, 22)] {
        for character in [class, method] {
            let result = goto_definition_at(&backend, &uri, line, character).await;
            assert!(result.is_none(), "{line}:{character} went to {result:?}");
        }
    }
    assert!(goto_definition_at(&backend, &uri, 7, 14).await.is_some());
}

#[tokio::test]
async fn test_goto_definition_see_tag_cross_file_no_namespace() {
    // @see in a file without namespace pointing to a class in another file.
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Models/SupervisorOptions.php",
            concat!(
                "<?php\n",
                "namespace App\\Models;\n",
                "class SupervisorOptions {\n",
                "    public int $balanceCooldown = 3;\n",
                "}\n",
            ),
        )],
    );

    let config_uri = Uri::parse("file:///config/horizon.php").unwrap();
    let config_text = concat!(
        "<?php\n",
        "use App\\Models\\SupervisorOptions;\n",
        "$defaults = [\n",
        "    'balanceCooldown' => 3, /** @see SupervisorOptions::$balanceCooldown */\n",
        "];\n",
    );

    open_php(&backend, &config_uri, config_text).await;

    // Click on "SupervisorOptions" in the @see tag (line 3)

    // within "SupervisorOptions"
    let result = goto_definition_at(&backend, &config_uri, 3, 40).await;
    assert!(
        result.is_some(),
        "Should resolve @see class reference cross-file from a no-namespace config file"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("Models/SupervisorOptions.php"),
                "Should point to SupervisorOptions.php, got: {:?}",
                path
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_see_tag_self_member_in_class_docblock() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_self_see.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Foo {\n",
        "    public function bar(): void {}\n",
        "\n",
        "    /**\n",
        "     * @see self::bar()\n",
        "     */\n",
        "    public function baz(): void {}\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 5, 18).await;
    assert!(
        result.is_some(),
        "Should resolve @see self::bar() member reference"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.range.start.line, 2, "bar() is defined on line 2");
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_see_tag_unqualified_own_method() {
    // phpDocumentor reads a bare `name()` in @see as the documented
    // class's own member before it reads it as a global function.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test_unqualified_see.php").unwrap();
    let text = concat!(
        "<?php\n",
        "/**\n",
        " * Decides what a test covers. {@see covers()} draws that line.\n",
        " */\n",
        "final class QodanaChecker {\n",
        "    public function covers(int $case): bool { return true; }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // within "covers"
    let result = goto_definition_at(&backend, &uri, 2, 39).await;
    assert!(
        result.is_some(),
        "Should resolve an unqualified @see reference to the documented class's method"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 5,
                "covers() is defined on line 5"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chained_property_cross_file() {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/UserRepository.php",
                "<?php\nnamespace App;\n\nclass UserRepository {\n    public function getById(int $id): void {}\n}\n",
            ),
            (
                "src/UserService.php",
                "<?php\nnamespace App;\n\nuse App\\UserRepository;\n\nclass UserService {\n    private UserRepository $userRepository;\n\n    public function find(int $id): void {\n        $this->userRepository->getById($id);\n    }\n}\n",
            ),
        ],
    );

    // Open UserService.php
    let svc_path = dir.path().join("src/UserService.php");
    let svc_uri = Uri::from_file_path(&svc_path).unwrap();
    let svc_content = std::fs::read_to_string(&svc_path).unwrap();
    open_php(&backend, &svc_uri, &svc_content).await;

    // Click on "getById" in `$this->userRepository->getById($id)` on line 9
    let result = goto_definition_at(&backend, &svc_uri, 9, 35).await;
    assert!(
        result.is_some(),
        "Should resolve $this->userRepository->getById() cross-file via PSR-4"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("UserRepository.php"),
                "Should jump to UserRepository.php, got: {}",
                location.uri
            );
            assert_eq!(
                location.range.start.line, 4,
                "getById is declared on line 4 in UserRepository.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chained_property_cross_file_docblock() {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/UserRepository.php",
                "<?php\nnamespace App;\n\nclass UserRepository {\n    public function getById(int $id): void {}\n}\n",
            ),
            (
                "src/UserService.php",
                "<?php\nnamespace App;\n\nuse App\\UserRepository;\n\nclass UserService {\n    /** @var UserRepository */\n    private $userRepository;\n\n    public function find(int $id): void {\n        $this->userRepository->getById($id);\n    }\n}\n",
            ),
        ],
    );

    let svc_path = dir.path().join("src/UserService.php");
    let svc_uri = Uri::from_file_path(&svc_path).unwrap();
    let svc_content = std::fs::read_to_string(&svc_path).unwrap();
    open_php(&backend, &svc_uri, &svc_content).await;

    // Click on "getById" on line 10
    let result = goto_definition_at(&backend, &svc_uri, 10, 35).await;
    assert!(
        result.is_some(),
        "Should resolve $this->userRepository->getById() cross-file via @var docblock"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("UserRepository.php"),
                "Should jump to UserRepository.php, got: {}",
                location.uri
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chained_property_docblock_type() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                         // 0
        "class UserRepository {\n",                        // 1
        "    public function getById(int $id): void {}\n", // 2
        "}\n",                                             // 3
        "\n",                                              // 4
        "class UserService {\n",                           // 5
        "    /** @var UserRepository */\n",                // 6
        "    private $userRepository;\n",                  // 7
        "\n",                                              // 8
        "    public function find(int $id): void {\n",     // 9
        "        $this->userRepository->getById($id);\n",  // 10
        "    }\n",                                         // 11
        "}\n",                                             // 12
    );

    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 10, 35).await;
    assert!(
        result.is_some(),
        "Should resolve $this->userRepository->getById() via @var docblock type"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "getById is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chain_with_trait_and_promoted_props() {
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/SomeTrait.php",
                "<?php\nnamespace App;\n\ntrait SomeTrait {\n    private function helper(): bool { return true; }\n}\n",
            ),
            (
                "src/Repository.php",
                "<?php\nnamespace App;\n\nclass Repository {\n    public function findById(int $id): void {}\n}\n",
            ),
            (
                "src/Service.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "\n",
                    "use App\\SomeTrait;\n",
                    "use App\\Repository;\n",
                    "\n",
                    "class Service {\n",
                    "    use SomeTrait;\n",
                    "\n",
                    "    private Repository $repository;\n",
                    "\n",
                    "    public function __construct(\n",
                    "        private Repository $otherRepo,\n",
                    "    ) {\n",
                    "        $this->repository = new Repository();\n",
                    "    }\n",
                    "\n",
                    "    public function handle(int $id): void {\n",
                    "        $this->repository->findById($id);\n",
                    "        $this->otherRepo->findById($id);\n",
                    "    }\n",
                    "}\n",
                ),
            ),
        ],
    );

    // Only open Service.php — Repository.php and SomeTrait.php stay closed.
    let svc_path = dir.path().join("src/Service.php");
    let svc_uri = Uri::from_file_path(&svc_path).unwrap();
    let svc_content = std::fs::read_to_string(&svc_path).unwrap();
    open_php(&backend, &svc_uri, &svc_content).await;

    let result = goto_definition_at(&backend, &svc_uri, 18, 34).await;
    assert!(
        result.is_some(),
        "Should resolve $this->repository->findById() cross-file (regular property)"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("Repository.php"),
                "Should jump to Repository.php, got: {}",
                location.uri
            );
        }
        other => panic!("Expected Scalar, got: {:?}", other),
    }

    let result2 = goto_definition_at(&backend, &svc_uri, 19, 32).await;
    assert!(
        result2.is_some(),
        "Should resolve $this->otherRepo->findById() cross-file (promoted property)"
    );
    match result2.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("Repository.php"),
                "Should jump to Repository.php, got: {}",
                location.uri
            );
        }
        other => panic!("Expected Scalar, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chain_untyped_property_constructor_assigned() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                          // 0
        "class Repository {\n",                             // 1
        "    public function findById(int $id): void {}\n", // 2
        "}\n",                                              // 3
        "\n",                                               // 4
        "class Service {\n",                                // 5
        "    private $repository;\n",                       // 6
        "\n",                                               // 7
        "    public function __construct() {\n",            // 8
        "        $this->repository = new Repository();\n",  // 9
        "    }\n",                                          // 10
        "\n",                                               // 11
        "    public function handle(int $id): void {\n",    // 12
        "        $this->repository->findById($id);\n",      // 13
        "    }\n",                                          // 14
        "}\n",                                              // 15
    );

    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 13, 33).await.expect(
        "Should resolve $this->repository->findById() via constructor assignment type inference",
    );

    match result {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "findById is declared on line 2 (untyped constructor-assigned)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chain_promoted_property_new_default() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                           // 0
        "class Repository {\n",                              // 1
        "    public function findById(int $id): void {}\n",  // 2
        "}\n",                                               // 3
        "\n",                                                // 4
        "class Service {\n",                                 // 5
        "    public function __construct(\n",                // 6
        "        private $repository = new Repository(),\n", // 7
        "    ) {}\n",                                        // 8
        "\n",                                                // 9
        "    public function handle(int $id): void {\n",     // 10
        "        $this->repository->findById($id);\n",       // 11
        "    }\n",                                           // 12
        "}\n",                                               // 13
    );

    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 11, 33).await;
    let result = result.expect(
        "Should resolve $this->repository->findById() via promoted property new-default type inference",
    );

    match result {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                location.range.start.line, 2,
                "findById is declared on line 2 (promoted new-default)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chain_untyped_constructor_assigned_cross_file_fqn() {
    // The class name in `new Repository()` is a short name imported via `use`.
    // Verify that constructor-inferred types resolve to FQN so that
    // cross-file go-to-definition works without short-name fallback logic.
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Repository.php",
                "<?php\nnamespace App;\n\nclass Repository {\n    public function findById(int $id): void {}\n}\n",
            ),
            (
                "src/Service.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "\n",
                    "use App\\Repository;\n",
                    "\n",
                    "class Service {\n",
                    "    private $repository;\n",
                    "\n",
                    "    public function __construct() {\n",
                    "        $this->repository = new Repository();\n",
                    "    }\n",
                    "\n",
                    "    public function handle(int $id): void {\n",
                    "        $this->repository->findById($id);\n",
                    "    }\n",
                    "}\n",
                ),
            ),
        ],
    );

    let svc_path = dir.path().join("src/Service.php");
    let svc_uri = Uri::from_file_path(&svc_path).unwrap();
    let svc_content = std::fs::read_to_string(&svc_path).unwrap();
    open_php(&backend, &svc_uri, &svc_content).await;

    // Click on "findById" in `$this->repository->findById($id)` on line 13
    let result = goto_definition_at(&backend, &svc_uri, 13, 34).await;
    assert!(
        result.is_some(),
        "Should resolve $this->repository->findById() cross-file via constructor-inferred FQN"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("Repository.php"),
                "Should jump to Repository.php, got: {}",
                location.uri
            );
            assert_eq!(
                location.range.start.line, 4,
                "findById is declared on line 4 in Repository.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_goto_definition_chain_promoted_new_default_cross_file_fqn() {
    // Promoted parameter with `new ClassName()` default where the class
    // name is a short name imported via `use`. Verify FQN resolution.
    let (backend, dir) = create_psr4_workspace(
        r#"{ "autoload": { "psr-4": { "App\\": "src/" } } }"#,
        &[
            (
                "src/Repository.php",
                "<?php\nnamespace App;\n\nclass Repository {\n    public function findById(int $id): void {}\n}\n",
            ),
            (
                "src/Service.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "\n",
                    "use App\\Repository;\n",
                    "\n",
                    "class Service {\n",
                    "    public function __construct(\n",
                    "        private $repository = new Repository(),\n",
                    "    ) {}\n",
                    "\n",
                    "    public function handle(int $id): void {\n",
                    "        $this->repository->findById($id);\n",
                    "    }\n",
                    "}\n",
                ),
            ),
        ],
    );

    let svc_path = dir.path().join("src/Service.php");
    let svc_uri = Uri::from_file_path(&svc_path).unwrap();
    let svc_content = std::fs::read_to_string(&svc_path).unwrap();
    open_php(&backend, &svc_uri, &svc_content).await;

    // Click on "findById" in `$this->repository->findById($id)` on line 11
    let result = goto_definition_at(&backend, &svc_uri, 11, 34).await;
    assert!(
        result.is_some(),
        "Should resolve $this->repository->findById() cross-file via promoted-param new-default FQN"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert!(
                location.uri.path().ends_with("Repository.php"),
                "Should jump to Repository.php, got: {}",
                location.uri
            );
            assert_eq!(
                location.range.start.line, 4,
                "findById is declared on line 4 in Repository.php"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_untyped_inference_skipped_when_native_type_exists() {
    // A property with a native type hint should not be overridden by
    // constructor assignment inference, even if the constructor assigns
    // a different class.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                               // 0
        "class Dog {\n",                         // 1
        "    public function bark(): void {}\n", // 2
        "}\n",                                   // 3
        "class Cat {\n",                         // 4
        "    public function meow(): void {}\n", // 5
        "}\n",                                   // 6
        "\n",                                    // 7
        "class Shelter {\n",                     // 8
        "    private Dog $pet;\n",               // 9
        "\n",                                    // 10
        "    public function __construct() {\n", // 11
        "        $this->pet = new Cat();\n",     // 12
        "    }\n",                               // 13
        "\n",                                    // 14
        "    public function demo(): void {\n",  // 15
        "        $this->pet->bark();\n",         // 16
        "    }\n",                               // 17
        "}\n",                                   // 18
    );

    open_php(&backend, &uri, text).await;

    // Click on "bark" — should resolve to Dog::bark(), not Cat
    let result = goto_definition_at(&backend, &uri, 16, 22).await;
    assert!(
        result.is_some(),
        "Should resolve $this->pet->bark() via native Dog type, not constructor-inferred Cat"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "bark() is on Dog (line 2), not Cat"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn test_untyped_inference_skipped_when_docblock_type_exists() {
    // A property with a @var docblock type should not be overridden by
    // constructor assignment inference.
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                               // 0
        "class Dog {\n",                         // 1
        "    public function bark(): void {}\n", // 2
        "}\n",                                   // 3
        "class Cat {\n",                         // 4
        "    public function meow(): void {}\n", // 5
        "}\n",                                   // 6
        "\n",                                    // 7
        "class Shelter {\n",                     // 8
        "    /** @var Dog */\n",                 // 9
        "    private $pet;\n",                   // 10
        "\n",                                    // 11
        "    public function __construct() {\n", // 12
        "        $this->pet = new Cat();\n",     // 13
        "    }\n",                               // 14
        "\n",                                    // 15
        "    public function demo(): void {\n",  // 16
        "        $this->pet->bark();\n",         // 17
        "    }\n",                               // 18
        "}\n",                                   // 19
    );

    open_php(&backend, &uri, text).await;

    // Click on "bark" — should resolve to Dog::bark() via @var, not Cat
    let result = goto_definition_at(&backend, &uri, 17, 22).await;
    assert!(
        result.is_some(),
        "Should resolve $this->pet->bark() via @var Dog, not constructor-inferred Cat"
    );
    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "bark() is on Dog (line 2), not Cat"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// A method with no declared return type and no `@return` docblock only
/// has a type at all if its body is scanned for `return` statements.
/// Hover has always done that; go-to-definition resolves the same
/// expression, so it must land on the member too.
#[tokio::test]
async fn test_goto_definition_through_body_inferred_return_type() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // 0
        "class Widget {\n",                              // 1
        "    public function spin(): void {}\n",         // 2
        "}\n",                                           // 3
        "class Factory {\n",                             // 4
        "    public function make() {\n",                // 5
        "        return new Widget();\n",                // 6
        "    }\n",                                       // 7
        "}\n",                                           // 8
        "class Client {\n",                              // 9
        "    public function run(Factory $f): void {\n", // 10
        "        $f->make()->spin();\n",                 // 11
        "    }\n",                                       // 12
        "}\n",                                           // 13
    );

    open_php(&backend, &uri, text).await;

    // Click on "spin" in `$f->make()->spin()`.
    let result = goto_definition_at(&backend, &uri, 11, 22).await;
    let result = result.expect("make()'s return type is inferable from its body");
    match result {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "spin() is declared on Widget (line 2)"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

// ─── Property Hook Bodies ──────────────────────────────────────────────────

#[tokio::test]
async fn definition_inside_property_hook_get_expression() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Product.php",
            concat!(
                "<?php\n",
                "namespace App;\n",
                "\n",
                "final class Product {\n",
                "    public function discountedMinor(): int {\n",
                "        return 100;\n",
                "    }\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///order.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "final class OrderLine {\n",
        "    public int $lineMinor {\n",
        "        get => $this->product->discountedMinor() * $this->quantity;\n",
        "    }\n",
        "\n",
        "    public function __construct(\n",
        "        public readonly Product $product,\n",
        "        public readonly int $quantity,\n",
        "    ) {}\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "discountedMinor" in get => $this->product->discountedMinor()
    // Line 5: "        get => $this->product->discountedMinor() * $this->quantity;"
    let result = goto_definition_at(&backend, &uri, 5, 38).await;
    assert!(
        result.is_some(),
        "Should resolve discountedMinor() inside a property hook get expression"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            let path = location.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Product.php"),
                "Should point to Product.php, got: {:?}",
                path
            );
            assert_eq!(
                location.range.start.line, 4,
                "discountedMinor() is declared on line 4"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_inside_property_hook_block_body() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '$' . $this->amount;\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public string $label {\n",
        "        get {\n",
        "            return $this->price->format();\n",
        "        }\n",
        "        set(string $value) {\n",
        "            $this->price = new Price();\n",
        "        }\n",
        "    }\n",
        "    public Price $price;\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "format" in $this->price->format() on line 9
    let result = goto_definition_at(&backend, &uri, 9, 34).await;
    assert!(
        result.is_some(),
        "Should resolve format() inside a property hook block body"
    );

    match result.unwrap() {
        DefinitionResponse::Definition(Definition::Location(location)) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_of_local_assigned_inside_property_hook() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///hook_local.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public string $label {\n",
        "        get {\n",
        "            $p = $this->price;\n",
        "            return $p->format();\n",
        "        }\n",
        "    }\n",
        "    public Price $price;\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "format" in `$p->format()` on line 10, where `$p` is a
    // local assigned earlier in the same hook body.
    match goto_definition_at(&backend, &uri, 10, 26).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_through_declared_set_hook_value() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///hook_set_param.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public string $label {\n",
        "        set(Price $value) => $this->stored = $value->format();\n",
        "    }\n",
        "    public string $stored;\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Click on "format" in `$value->format()`, an expression-bodied hook
    // whose parameter list sits outside the body.
    match goto_definition_at(&backend, &uri, 8, 55).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_through_implicit_set_hook_value() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///hook_implicit_value.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public Price $label {\n",
        "        set {\n",
        "            $this->stored = $value->format();\n",
        "        }\n",
        "    }\n",
        "    public string $stored;\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // `set` with no parameter list still receives `$value`, typed as the
    // property.  Click on "format" in `$value->format()`.
    match goto_definition_at(&backend, &uri, 9, 39).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_inside_promoted_property_hook() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///promoted_hook.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public string $stored = '';\n",
        "    public function __construct(\n",
        "        public Price $price,\n",
        "        public Price $latest {\n",
        "            get => $this->price;\n",
        "            set {\n",
        "                $this->stored = $value->format();\n",
        "            }\n",
        "        },\n",
        "    ) {}\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // A constructor-promoted property carries its hooks in the parameter
    // list rather than as a class member.  Click "format" on line 13.
    match goto_definition_at(&backend, &uri, 13, 42).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_of_property_named_by_a_parent_hook_call() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///parent_hook_call.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Base {\n",
        "    public string $label {\n",
        "        get => 'base';\n",
        "    }\n",
        "}\n",
        "class Child extends Base {\n",
        "    public string $label {\n",
        "        get => parent::$label::get() . '!';\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // `parent::$label::get()` names the parent's property, so the `$label`
    // token navigates to its declaration on line 2.
    match goto_definition_at(&backend, &uri, 8, 26).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "Base::$label is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_through_implicit_set_hook_value_inside_a_namespace() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///hook_implicit_value_ns.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public Price $label {\n",
        "        set {\n",
        "            $this->stored = $value->format();\n",
        "        }\n",
        "    }\n",
        "    public string $stored;\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // The property's `Price` hint is written inside `namespace App`, so the
    // implicit `$value` is `App\Price`. Click on "format".
    match goto_definition_at(&backend, &uri, 10, 39).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 3,
                "format() is declared on line 3"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_through_implicit_value_of_an_arrow_bodied_set_hook() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///arrow_set_hook.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Price {\n",
        "    public function format(): string {\n",
        "        return '0';\n",
        "    }\n",
        "}\n",
        "class Item {\n",
        "    public string $stored = '';\n",
        "    public Price $latest {\n",
        "        get => new Price();\n",
        "        set => $this->stored = $value->format();\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // An arrow-bodied `set` hook receives `$value` too, with no parameter
    // list to hang it on.  Click "format" on line 10.
    match goto_definition_at(&backend, &uri, 10, 40).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "format() is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

#[tokio::test]
async fn definition_of_a_plain_parent_property_named_by_a_hook_call() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///parent_plain_prop.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Point {\n",
        "    public int $x;\n",
        "    public int $y;\n",
        "}\n",
        "class Guarded extends Point {\n",
        "    public int $x {\n",
        "        set {\n",
        "            parent::$x::set($value);\n",
        "        }\n",
        "    }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // The parent property a hook call names need not be hooked itself.
    match goto_definition_at(&backend, &uri, 8, 21).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(
                location.range.start.line, 2,
                "Point::$x is declared on line 2"
            );
        }
        other => panic!("Expected Scalar location, got: {:?}", other),
    }
}

/// Regression for github #412: Ctrl+Click on a method name at its own
/// declaration site in a class that implements an interface must return the
/// concrete method's own location, not the interface declaration.
/// Editors detect "definition == cursor position" as the cue to show
/// usages; jumping to the interface makes the concrete method's usages
/// unreachable.  The `implements` clause is the place that navigates to
/// the interface.
#[tokio::test]
async fn test_goto_definition_implements_method_declaration_returns_self_location() {
    let (backend, dir) = create_psr4_workspace(
        r#"{
            "autoload": { "psr-4": { "App\\": "src/" } }
        }"#,
        &[
            (
                "src/LoggerInterface.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "interface LoggerInterface {\n",
                    "    public function log(string $message): void;\n",
                    "}\n",
                ),
            ),
            (
                "src/FileLogger.php",
                concat!(
                    "<?php\n",
                    "namespace App;\n",
                    "class FileLogger implements LoggerInterface {\n",
                    "    public function log(string $message): void {}\n",
                    "}\n",
                ),
            ),
        ],
    );

    let logger_path = dir.path().join("src/FileLogger.php");
    let logger_uri = Uri::from_file_path(&logger_path).unwrap();
    let logger_content = std::fs::read_to_string(&logger_path).unwrap();

    open_php(&backend, &logger_uri, &logger_content).await;

    // Click on "log" in `    public function log(` on line 3 (0-indexed).
    // "    public function " = 20 chars, so `log` starts at character 20.
    let result = goto_definition_at(&backend, &logger_uri, 3, 20).await;
    let locations = match result {
        Some(DefinitionResponse::Definition(Definition::LocationList(locs))) => locs,
        Some(DefinitionResponse::Definition(Definition::Location(loc))) => vec![loc],
        other => panic!("Expected self-location, got: {other:?}"),
    };
    assert_eq!(locations.len(), 1, "should return exactly one location");
    assert_eq!(
        locations[0].uri, logger_uri,
        "should return the concrete method's own location, not the interface declaration"
    );
    assert_eq!(
        locations[0].range.start.line, 3,
        "should point back to the concrete method declaration line"
    );
    assert_eq!(
        (
            locations[0].range.start.character,
            locations[0].range.end.character
        ),
        (20, 23),
        "the range must cover the method name the cursor sits on, which is what \
         editors compare against the cursor to decide to show usages"
    );
}

/// The same for a method that overrides a parent class rather than
/// implementing an interface: the declaration answers with itself, and the
/// `extends` clause is the place that navigates to the parent.
#[tokio::test]
async fn test_goto_definition_overriding_method_declaration_returns_self_location() {
    let backend = create_test_backend();

    let uri = Uri::parse("file:///override_declaration.php").unwrap();
    let text = concat!(
        "<?php\n",
        "abstract class Animal {\n",
        "    abstract public function speak(): string;\n",
        "}\n",
        "class Dog extends Animal {\n",
        "    public function speak(): string { return 'woof'; }\n",
        "}\n",
    );

    open_php(&backend, &uri, text).await;

    // Line 5, character 20 is the `speak` of `    public function speak(`.
    let locations = match goto_definition_at(&backend, &uri, 5, 20).await {
        Some(DefinitionResponse::Definition(Definition::LocationList(locs))) => locs,
        Some(DefinitionResponse::Definition(Definition::Location(loc))) => vec![loc],
        other => panic!("Expected self-location, got: {other:?}"),
    };
    assert_eq!(locations.len(), 1, "should return exactly one location");
    assert_eq!(locations[0].uri, uri);
    assert_eq!(
        locations[0].range.start.line, 5,
        "should point back to Dog::speak, not Animal::speak on line 2"
    );
}

// ─── Semi-reserved keywords used as member names ────────────────────────────

/// `$n->class`, `$n->list`, `$n->default()`, `$n->match()`: a member whose
/// name is also a PHP keyword is an ordinary member access, not a keyword
/// the resolver should fall past.
#[tokio::test]
async fn test_goto_definition_member_named_like_a_keyword() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///keyword_members.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Node {\n",
        "    public string $class = '';\n",
        "    public array $list = [];\n",
        "    public function default(): void {}\n",
        "    public function match(): void {}\n",
        "    public static function print(): void {}\n",
        "}\n",
        "function test(Node $n): void {\n",
        "    $n->class;\n",
        "    $n->list;\n",
        "    $n->default();\n",
        "    $n->match();\n",
        "    Node::print();\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    for (line, character, declared_on) in
        [(9, 9, 2), (10, 9, 3), (11, 9, 4), (12, 9, 5), (13, 11, 6)]
    {
        let locations = crate::common::definition_locations(
            crate::common::goto_definition_at(&backend, &uri, line, character).await,
        );
        assert_eq!(
            locations
                .iter()
                .map(|l| l.range.start.line)
                .collect::<Vec<_>>(),
            vec![declared_on],
            "line {line}: the keyword-named member should resolve to its declaration"
        );
    }
}

// ─── `parent::CONST` resolves on the parent, not the redeclaring child ──────

#[tokio::test]
async fn test_goto_definition_parent_constant_skips_the_child_redeclaration() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///parent_const.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Base {\n",
        "    const LIMIT = 1;\n",
        "}\n",
        "class Child extends Base {\n",
        "    const LIMIT = 2;\n",
        "    public function f(): int {\n",
        "        return parent::LIMIT + self::LIMIT;\n",
        "    }\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    let parent = crate::common::definition_locations(
        crate::common::goto_definition_at(&backend, &uri, 7, 25).await,
    );
    assert_eq!(
        parent
            .iter()
            .map(|l| l.range.start.line)
            .collect::<Vec<_>>(),
        vec![2],
        "parent::LIMIT should resolve to Base::LIMIT"
    );
    let own = crate::common::definition_locations(
        crate::common::goto_definition_at(&backend, &uri, 7, 41).await,
    );
    assert_eq!(
        own.iter().map(|l| l.range.start.line).collect::<Vec<_>>(),
        vec![5],
        "self::LIMIT should resolve to Child::LIMIT"
    );
}

/// A `@property` tag is found in the docblock of the class that declares
/// it, not at the first tag of that name anywhere in the file.
#[tokio::test]
async fn test_goto_definition_virtual_property_in_its_own_classs_docblock() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///virtual_props.php").unwrap();
    let text = concat!(
        "<?php\n",
        "/** @property int $id */\n",
        "class First {}\n",
        "/** @property string $id */\n",
        "class Second {}\n",
        "function f(Second $s): void {\n",
        "    $s->id;\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;
    let result = goto_definition_at(&backend, &uri, 6, 9).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        location.range.start.line, 3,
        "Second's tag, got {location:?}"
    );
}

#[tokio::test]
async fn test_goto_definition_attribute_named_argument() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",
        "#[\\Attribute]\n",
        "class Foo {\n",
        "    private string $plain = '';\n",
        "    public function __construct(public ?string $bar = null, string $plain = '') {}\n",
        "}\n",
        "#[Foo(bar: 'hello', plain: 'x')]\n",
        "class Baz {}\n",
    );
    open_php(&backend, &uri, text).await;

    match goto_definition_at(&backend, &uri, 6, 7).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            assert_eq!(location.uri, uri);
            assert_eq!(
                (location.range.start.line, location.range.start.character),
                // The parameter's `$name` token, `$` included, which is where
                // a definition of a variable or parameter is reported.
                (4, 47),
                "the label jumps to the promoted parameter"
            );
        }
        other => panic!("Expected a location, got: {:?}", other),
    }

    // A label naming a plain parameter names that parameter all the same,
    // so it lands on the parameter's own token and not on the same-named
    // property of the class.
    match goto_definition_at(&backend, &uri, 6, 21).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => assert_eq!(
            location.range.start.line, 4,
            "the label jumps to the parameter it fills, got: {location:?}"
        ),
        other => panic!("Expected a location, got: {:?}", other),
    }
}

/// A container that inherits `get()` through overrides whose docblocks
/// state no return type keeps the conditional return type of the interface
/// that declares one, so a lookup by `::class` is that class, on whichever
/// line the chain continues.  The override nearest the call spells the
/// omitted argument's default with a class constant of its own namespace,
/// which is what the condition is decided against.  The three interfaces
/// share their short name, as PSR's, Symfony's and Drupal's container
/// interfaces do.
#[tokio::test]
async fn test_goto_definition_after_class_string_lookup_through_overrides() {
    let composer =
        r#"{"autoload":{"psr-4":{"Psr\\":"psr/","Sym\\":"sym/","Site\\":"site/","App\\":"app/"}}}"#;
    let psr = "<?php\nnamespace Psr;\ninterface ContainerInterface {\n    /** @return mixed Entry. */\n    public function get(string $id);\n}\n";
    let sym_interface = "<?php\nnamespace Sym;\nuse Psr\\ContainerInterface as PsrContainerInterface;\ninterface ContainerInterface extends PsrContainerInterface {\n    public const EXCEPTION_ON_INVALID_REFERENCE = 1;\n    /**\n     * @template C of object\n     * @template B of self::*_REFERENCE\n     * @param string|class-string<C> $id\n     * @param B $invalidBehavior\n     * @return ($id is class-string<C> ? (B is 0|1 ? C|object : C|object|null) : (B is 0|1 ? object : object|null))\n     */\n    public function get(string $id, int $invalidBehavior = self::EXCEPTION_ON_INVALID_REFERENCE): ?object;\n}\n";
    let sym_container = "<?php\nnamespace Sym;\nclass Container implements ContainerInterface {\n    /**\n     * Gets a service.\n     *\n     * @see ContainerInterface\n     */\n    public function get(string $id, int $invalidBehavior = self::EXCEPTION_ON_INVALID_REFERENCE): ?object { return null; }\n}\n";
    let sym_builder = "<?php\nnamespace Sym;\nclass ContainerBuilder extends Container {\n    /** @see Container */\n    public function get(string $id, int $invalidBehavior = ContainerInterface::EXCEPTION_ON_INVALID_REFERENCE): ?object { return null; }\n}\n";
    let site_interface = "<?php\nnamespace Site;\nuse Sym\\ContainerInterface as BaseContainerInterface;\ninterface ContainerInterface extends BaseContainerInterface {\n    public function getServiceIds();\n}\n";
    let site_builder = "<?php\nnamespace Site;\nuse Sym\\ContainerBuilder as SymfonyContainerBuilder;\nclass ContainerBuilder extends SymfonyContainerBuilder implements ContainerInterface {\n    public function getServiceIds() { return []; }\n}\n";
    let manager =
        "<?php\nnamespace App;\ninterface Manager {\n    public function storage(): void;\n}\n";
    let run = concat!(
        "<?php\n",
        "namespace App;\n",
        "use Site\\ContainerBuilder;\n",
        "final class Run {\n",
        "    public function run(ContainerBuilder $builder): void {\n",
        "        $builder->get(Manager::class)->storage();\n",
        "        $builder->get(Manager::class)\n",
        "            ->storage();\n",
        "    }\n",
        "}\n",
    );
    let (backend, dir) = create_psr4_workspace(
        composer,
        &[
            ("psr/ContainerInterface.php", psr),
            ("sym/ContainerInterface.php", sym_interface),
            ("sym/Container.php", sym_container),
            ("sym/ContainerBuilder.php", sym_builder),
            ("site/ContainerInterface.php", site_interface),
            ("site/ContainerBuilder.php", site_builder),
            ("app/Manager.php", manager),
            ("app/Run.php", run),
        ],
    );
    let uri = open_php_at(&backend, &dir, "app/Run.php", run).await;
    let manager_uri = Uri::from_file_path(dir.path().join("app/Manager.php")).unwrap();
    for (line, character) in [(5, 41), (7, 16)] {
        let response = goto_definition_at(&backend, &uri, line, character).await;
        let Some(DefinitionResponse::Definition(Definition::Location(location))) = response else {
            panic!("line {line}: {response:?}");
        };
        assert_eq!(location.uri, manager_uri, "line {line}");
    }
}

// ─── Named-argument labels ──────────────────────────────────────────────────

/// A label at a call site names the parameter it fills, so going to its
/// definition lands on that parameter's `$name` token — which, for a
/// constructor-promoted property, is where the property is declared.
#[tokio::test]
async fn goto_definition_from_a_constructor_label_lands_on_the_promoted_property() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_def.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class SelectField\n",
        "{\n",
        "    public function __construct(\n",
        "        public string $name = '',\n",
        "    ) {}\n",
        "}\n",
        "\n",
        "$a = new SelectField(name: 'dashboard');\n",
    );
    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 8, 25).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(location.range.start.line, 4, "got {location:?}");
    assert_eq!(location.range.start.character, 22, "got {location:?}");
}

/// The same, across files: the label jumps to the constructor of the class
/// the call names, wherever that class lives.
#[tokio::test]
async fn goto_definition_from_a_label_reaches_another_file() {
    let class = concat!(
        "<?php\n",
        "namespace App;\n",
        "class SelectField\n",
        "{\n",
        "    public function __construct(\n",
        "        public string $name = '',\n",
        "    ) {}\n",
        "}\n",
    );
    let (backend, dir) = create_psr4_workspace(
        r#"{"autoload": {"psr-4": {"App\\": "src/"}}}"#,
        &[("src/SelectField.php", class)],
    );
    let definition_uri = crate::common::workspace_uri(&backend, "src/SelectField.php");
    open_php(&backend, &definition_uri, class).await;

    let usage = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "$a = new SelectField(name: 'dashboard');\n",
    );
    let usage_path = dir.path().join("src/usage.php");
    std::fs::write(&usage_path, usage).unwrap();
    let usage_uri = Uri::from_file_path(&usage_path).unwrap();
    open_php(&backend, &usage_uri, usage).await;

    let result = goto_definition_at(&backend, &usage_uri, 3, 25).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(location.uri, definition_uri, "got {location:?}");
    assert_eq!(location.range.start.line, 5, "got {location:?}");
    assert_eq!(location.range.start.character, 22, "got {location:?}");
}

/// A label of a plain method parameter jumps to that parameter, not to a
/// property of the same name.
#[tokio::test]
async fn goto_definition_from_a_method_label_lands_on_the_parameter() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_method.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Renderer\n",
        "{\n",
        "    public string $field = '';\n",
        "\n",
        "    public function render(string $field): string\n",
        "    {\n",
        "        return $field;\n",
        "    }\n",
        "}\n",
        "\n",
        "(new Renderer())->render(field: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let result = goto_definition_at(&backend, &uri, 11, 29).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        location.range.start.line, 5,
        "the parameter, not the property"
    );
    assert_eq!(location.range.start.character, 34, "got {location:?}");
}

/// The `(line, character)` of `sub` inside the first occurrence of `needle`.
fn point_of(text: &str, needle: &str, sub: &str) -> (u32, u32) {
    let at = text.find(needle).expect(needle) + needle.find(sub).expect(sub);
    let line = text[..at].matches('\n').count() as u32;
    let line_start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
    (line, (at - line_start) as u32)
}

/// A standalone function's parameter is reachable from a label the same way a
/// method's is: the name written at the call is the name declared.
#[tokio::test]
async fn goto_definition_from_a_function_label_lands_on_the_parameter() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_function.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "function render(string $field): string\n",
        "{\n",
        "    return $field;\n",
        "}\n",
        "\n",
        "render(field: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = point_of(text, "render(field:", "field");
    let result = goto_definition_at(&backend, &uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(location.uri, uri);
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(text, "string $field", "$field"),
        "got {location:?}"
    );
}

/// An unqualified function call inside a namespace reaches the global function
/// of that name whenever the namespace declares none — which is how a helper
/// file is called from namespaced code.  The label names a parameter of that
/// global function, so it has to land there rather than on the namespaced
/// reading of the name, which exists nowhere.
#[tokio::test]
async fn goto_definition_from_a_label_reaches_a_global_function_a_namespace_falls_back_to() {
    let backend = create_test_backend();
    let helper_uri = Uri::parse("file:///helper.php").unwrap();
    let helper = "<?php\nfunction helper(string $name): string { return $name; }\n";
    open_php(&backend, &helper_uri, helper).await;

    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    let usage = "<?php\nnamespace App;\n\nhelper(name: 'x');\n";
    open_php(&backend, &usage_uri, usage).await;

    let (line, character) = point_of(usage, "helper(name:", "name");
    let result = goto_definition_at(&backend, &usage_uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected the label to reach the global function's parameter, got {result:?}");
    };
    assert_eq!(location.uri, helper_uri, "got {location:?}");
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(helper, "string $name", "$name"),
        "the `$name` token of the global `helper`"
    );
}

/// An attribute names its class the way `new` does: `#[Tag(...)]` in a
/// namespace is that namespace's `Tag`, and `#[\Tag(...)]` is the global one,
/// so each label lands on the parameter of the class it constructs.
#[tokio::test]
async fn an_attribute_label_follows_the_class_the_attribute_names() {
    let backend = create_test_backend();
    let global_uri = Uri::parse("file:///GlobalTag.php").unwrap();
    let global = concat!(
        "<?php\n",
        "#[\\Attribute]\n",
        "class Tag { public function __construct(public string $label = '') {} }\n",
    );
    open_php(&backend, &global_uri, global).await;

    let usage_uri = Uri::parse("file:///app_tag.php").unwrap();
    let usage = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "#[\\Attribute]\n",
        "class Tag {\n",
        "    public function __construct(public string $label = '') {}\n",
        "}\n",
        "\n",
        "#[Tag(label: 'local')]\n",
        "class First {}\n",
        "\n",
        "#[\\Tag(label: 'global')]\n",
        "class Second {}\n",
    );
    open_php(&backend, &usage_uri, usage).await;

    let (line, character) = point_of(usage, "#[Tag(label:", "label");
    let result = goto_definition_at(&backend, &usage_uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        location.uri, usage_uri,
        "App\\Tag's parameter, got {location:?}"
    );
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(usage, "string $label", "$label"),
    );

    let (line, character) = point_of(usage, "#[\\Tag(label:", "label");
    let result = goto_definition_at(&backend, &usage_uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        location.uri, global_uri,
        "the global Tag's parameter, got {location:?}"
    );
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(global, "string $label", "$label"),
    );
}

/// The fallback is PHP's rule, not a preference: when the namespace does
/// declare the function, its parameter is the one the label fills, and the
/// global function of the same name keeps its own.
#[tokio::test]
async fn a_label_binds_the_namespaced_function_when_one_is_declared() {
    let backend = create_test_backend();
    let helper_uri = Uri::parse("file:///helper.php").unwrap();
    let helper = "<?php\nfunction helper(string $name): string { return $name; }\n";
    open_php(&backend, &helper_uri, helper).await;

    let usage_uri = Uri::parse("file:///usage.php").unwrap();
    let usage = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "function helper(string $other): string { return $other; }\n",
        "\n",
        "helper(other: 'x');\n",
    );
    open_php(&backend, &usage_uri, usage).await;

    let (line, character) = point_of(usage, "helper(other:", "other");
    let result = goto_definition_at(&backend, &usage_uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        location.uri, usage_uri,
        "the namespaced function wins, got {location:?}"
    );
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(usage, "string $other", "$other"),
        "got {location:?}"
    );

    // The global function of the same name keeps its own parameter, and a
    // label naming it is not this function's.
    let global_line = point_of(helper, "string $name", "$name").0;
    assert_eq!(global_line, 1);
}

/// A trait's method declares the parameters its callers name, so a label at a
/// class using the trait lands on the trait's own token.
#[tokio::test]
async fn goto_definition_from_a_label_reaches_a_parameter_of_a_trait_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_trait.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait Renders\n",
        "{\n",
        "    public function render(string $field): string\n",
        "    {\n",
        "        return $field;\n",
        "    }\n",
        "}\n",
        "\n",
        "class Page\n",
        "{\n",
        "    use Renders;\n",
        "}\n",
        "\n",
        "(new Page())->render(field: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = point_of(text, "render(field:", "field");
    let result = goto_definition_at(&backend, &uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(text, "string $field", "$field"),
        "the trait's own parameter, got {location:?}"
    );
}

/// A label at a constructor a trait declares fills the property that
/// constructor promotes, exactly as a label at a class' own constructor does.
#[tokio::test]
async fn goto_definition_from_a_label_reaches_a_trait_constructor_s_property() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_trait_ctor.php").unwrap();
    let text = concat!(
        "<?php\n",
        "trait HasName\n",
        "{\n",
        "    public function __construct(public string $name = '') {}\n",
        "}\n",
        "\n",
        "class Field\n",
        "{\n",
        "    use HasName;\n",
        "}\n",
        "\n",
        "$field = new Field(name: 'x');\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = point_of(text, "Field(name:", "name");
    let result = goto_definition_at(&backend, &uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(text, "string $name", "$name"),
        "the promoted parameter of the trait's constructor, got {location:?}"
    );
}

/// An interface's method declares the parameter a label binds even though it
/// opens no scope of its own: the engine has the token, and it is the one the
/// implementing class' calls agree on.
#[tokio::test]
async fn goto_definition_from_a_label_reaches_a_parameter_of_an_interface_method() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_interface.php").unwrap();
    let text = concat!(
        "<?php\n",
        "interface Renders\n",
        "{\n",
        "    public function render(string $field): string;\n",
        "}\n",
        "\n",
        "function show(Renders $r): string\n",
        "{\n",
        "    return $r->render(field: 'x');\n",
        "}\n",
    );
    open_php(&backend, &uri, text).await;

    let (line, character) = point_of(text, "render(field:", "field");
    let result = goto_definition_at(&backend, &uri, line, character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("expected a location, got {result:?}");
    };
    assert_eq!(
        (location.range.start.line, location.range.start.character),
        point_of(text, "string $field", "$field"),
        "the interface's own parameter, got {location:?}"
    );
}

/// Line of the `name()` declaration `(new User)->name()` resolves to.
async fn definition_line_of_name_call(text: &str, file: &str) -> u32 {
    let backend = create_test_backend();
    let uri = Uri::parse(&format!("file:///{file}")).unwrap();
    open_php(&backend, &uri, text).await;
    let (line, call) = text
        .lines()
        .enumerate()
        .find(|(_, l)| l.contains("->name()"))
        .unwrap();
    let col = call.find("name()").unwrap() as u32 + 1;
    match goto_definition_at(&backend, &uri, line as u32, col).await {
        Some(DefinitionResponse::Definition(Definition::Location(location))) => {
            location.range.start.line
        }
        other => panic!("Expected a single location, got: {other:?}"),
    }
}

/// PHP takes the concrete method when one used trait declares it abstract
/// and another implements it, whatever the order of the `use` list.
#[tokio::test]
async fn test_goto_definition_concrete_trait_method_beats_abstract_one() {
    let text = concat!(
        "<?php\n",
        "trait NeedsName { abstract public function name(): string; }\n",
        "trait HasName { public function name(): string { return 'x'; } }\n",
        "class User { use NeedsName, HasName; }\n",
        "function f(): void { (new User)->name(); }\n",
    );
    assert_eq!(
        definition_line_of_name_call(text, "abstract_trait_first.php").await,
        2
    );
}

#[tokio::test]
async fn test_goto_definition_inherited_method_beats_abstract_trait_method() {
    let text = concat!(
        "<?php\n",
        "trait NeedsName { abstract public function name(): string; }\n",
        "class Base { public function name(): string { return 'b'; } }\n",
        "class User extends Base { use NeedsName; }\n",
        "function f(): void { (new User)->name(); }\n",
    );
    assert_eq!(
        definition_line_of_name_call(text, "abstract_trait_over_parent.php").await,
        2
    );
}

#[tokio::test]
async fn test_goto_definition_insteadof_keeps_abstract_trait_method() {
    let text = concat!(
        "<?php\n",
        "trait NeedsName { abstract public function name(): string; }\n",
        "trait HasName { public function name(): string { return 'x'; } }\n",
        "abstract class User { use NeedsName, HasName { NeedsName::name insteadof HasName; } }\n",
        "function f(User $u): void { $u->name(); }\n",
    );
    assert_eq!(
        definition_line_of_name_call(text, "abstract_trait_insteadof.php").await,
        1
    );
}

/// A real property one trait declares is what PHP reads, so it wins over a
/// `@property` tag another trait of the same class carries, whichever trait
/// comes first.
#[tokio::test]
async fn real_trait_property_wins_over_another_traits_property_tag() {
    use crate::common::{definition_locations, position_of, workspace_uri};
    let tagged = "<?php namespace Res;\nuse Psr\\Container\\ContainerInterface;\n/** @property ContainerInterface $container */\ntrait ControllerTrait {}\n";
    let aware = "<?php namespace Sym;\nuse Sym\\ContainerInterface;\ntrait ContainerAwareTrait {\n    /** @var ContainerInterface|null */\n    protected $container;\n}\n";
    let psr = "<?php namespace Psr\\Container; interface ContainerInterface { public function get(string $id); }\n";
    let sym = "<?php namespace Sym; interface ContainerInterface extends \\Psr\\Container\\ContainerInterface {}\n";
    let resource = "<?php namespace Res;\nuse Sym\\ContainerAwareTrait;\nclass ResourceController {\n    use ControllerTrait;\n    use ContainerAwareTrait;\n}\n";
    let (backend, _dir) = create_psr4_workspace(
        r#"{"autoload":{"psr-4":{"Res\\":"res/","Sym\\":"sym/","Psr\\Container\\":"psr/","App\\":"app/"}}}"#,
        &[
            ("res/ControllerTrait.php", tagged),
            ("res/ResourceController.php", resource),
            ("sym/ContainerAwareTrait.php", aware),
            ("sym/ContainerInterface.php", sym),
            ("psr/ContainerInterface.php", psr),
        ],
    );
    let uri = workspace_uri(&backend, "app/PromotionCouponController.php");
    let source = "<?php namespace App;\nuse Res\\ResourceController;\nclass PromotionCouponController extends ResourceController {\n    public function f(): void { $this->container->get('x'); }\n}\n";
    open_php(&backend, &uri, source).await;
    let at = position_of(source, "container->get");
    let locations =
        definition_locations(goto_definition_at(&backend, &uri, at.line, at.character).await);
    assert_eq!(locations.len(), 1, "{locations:?}");
    assert_eq!(
        locations[0].uri,
        workspace_uri(&backend, "sym/ContainerAwareTrait.php")
    );
    assert_eq!(locations[0].range.start, position_of(aware, "container;"));
}
