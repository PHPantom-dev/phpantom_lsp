use crate::common::{
    create_psr4_workspace, create_test_backend, definition_locations, goto_definition_at, open_php,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

// ─── Helper ─────────────────────────────────────────────────────────────────

async fn goto_type_definition(
    backend: &Backend,
    uri: &Uri,
    line: u32,
    character: u32,
) -> Option<TypeDefinitionResponse> {
    let params = TypeDefinitionParams {
        text_document_position_params: TextDocumentPositionParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            position: Position { line, character },
        },
        work_done_progress_params: WorkDoneProgressParams::default(),
        partial_result_params: PartialResultParams::default(),
    };
    backend.goto_type_definition(params).await.unwrap()
}

fn assert_single_location(response: TypeDefinitionResponse, expected_line: u32) -> Location {
    match response {
        TypeDefinitionResponse::Definition(Definition::Location(loc)) => {
            assert_eq!(
                loc.range.start.line, expected_line,
                "Expected type definition on line {}, got line {}",
                expected_line, loc.range.start.line
            );
            loc
        }
        TypeDefinitionResponse::Definition(Definition::LocationList(locs)) => {
            assert_eq!(
                locs.len(),
                1,
                "Expected exactly one location, got {}",
                locs.len()
            );
            assert_eq!(
                locs[0].range.start.line, expected_line,
                "Expected type definition on line {}, got line {}",
                expected_line, locs[0].range.start.line
            );
            locs[0].clone()
        }
        TypeDefinitionResponse::DefinitionLinkList(_) => {
            panic!("Expected Scalar or Array response, got Link");
        }
    }
}

fn assert_multiple_locations(
    response: TypeDefinitionResponse,
    expected_lines: &[u32],
) -> Vec<Location> {
    match response {
        TypeDefinitionResponse::Definition(Definition::LocationList(locs)) => {
            assert_eq!(
                locs.len(),
                expected_lines.len(),
                "Expected {} locations, got {}",
                expected_lines.len(),
                locs.len()
            );
            let mut actual_lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
            actual_lines.sort();
            let mut expected_sorted = expected_lines.to_vec();
            expected_sorted.sort();
            assert_eq!(actual_lines, expected_sorted, "Location lines don't match");
            locs
        }
        TypeDefinitionResponse::Definition(Definition::Location(loc)) => {
            assert_eq!(
                expected_lines.len(),
                1,
                "Got single location but expected {}",
                expected_lines.len()
            );
            assert_eq!(loc.range.start.line, expected_lines[0]);
            vec![loc]
        }
        TypeDefinitionResponse::DefinitionLinkList(_) => {
            panic!("Expected Array response, got Link");
        }
    }
}

// ─── Variable Type Definition ───────────────────────────────────────────────

#[tokio::test]
async fn test_variable_type_definition_from_type_hint() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                           // 0
        "class Logger {\n",                                  // 1
        "    public function info(): void {}\n",             // 2
        "}\n",                                               // 3
        "class Service {\n",                                 // 4
        "    public function run(Logger $logger): void {\n", // 5
        "        $logger->info();\n",                        // 6
        "    }\n",                                           // 7
        "}\n",                                               // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $logger in method body (line 6, char 9)
    let result = goto_type_definition(&backend, &uri, 6, 9).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for $logger"
    );
    assert_single_location(result.unwrap(), 1); // Logger class on line 1
}

#[tokio::test]
async fn test_variable_type_definition_from_assignment() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                    // 0
        "class User {\n",             // 1
        "    public string $name;\n", // 2
        "}\n",                        // 3
        "function test() {\n",        // 4
        "    $user = new User();\n",  // 5
        "    $user->name;\n",         // 6
        "}\n",                        // 7
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $user on line 6
    let result = goto_type_definition(&backend, &uri, 6, 5).await;
    assert!(result.is_some(), "Should resolve type definition for $user");
    assert_single_location(result.unwrap(), 1); // User class on line 1
}

#[tokio::test]
async fn test_this_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                              // 0
        "class MyClass {\n",                    // 1
        "    public function test(): void {\n", // 2
        "        $this->test();\n",             // 3
        "    }\n",                              // 4
        "}\n",                                  // 5
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $this (line 3, char 9)
    let result = goto_type_definition(&backend, &uri, 3, 9).await;
    assert!(result.is_some(), "Should resolve type definition for $this");
    assert_single_location(result.unwrap(), 1); // MyClass on line 1
}

// ─── Member Access Type Definition ──────────────────────────────────────────

#[tokio::test]
async fn test_method_return_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                              // 0
        "class Result {\n",                                     // 1
        "    public function value(): string { return ''; }\n", // 2
        "}\n",                                                  // 3
        "class Service {\n",                                    // 4
        "    public function getResult(): Result {\n",          // 5
        "        return new Result();\n",                       // 6
        "    }\n",                                              // 7
        "}\n",                                                  // 8
        "function test(Service $svc) {\n",                      // 9
        "    $svc->getResult();\n",                             // 10
        "}\n",                                                  // 11
    );
    open_php(&backend, &uri, text).await;

    // Cursor on getResult method call (line 10)
    let result = goto_type_definition(&backend, &uri, 10, 11).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for getResult()"
    );
    assert_single_location(result.unwrap(), 1); // Result class on line 1
}

#[tokio::test]
async fn test_type_definition_of_the_member_a_comment_names() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///see.php").unwrap();
    let text = concat!(
        "<?php\n",                                                  // 0
        "class Money {}\n",                                         // 1
        "class Rate {}\n",                                          // 2
        "class Order {\n",                                          // 3
        "    public Money $total;\n",                               // 4
        "    public function total(): Rate { return new Rate; }\n", // 5
        "}\n",                                                      // 6
        "/** @see Order::total() */\n",                             // 7
        "/** @see Order::$total */\n",                              // 8
        "function show(): void {}\n",                               // 9
    );
    open_php(&backend, &uri, text).await;

    for (line, declared) in [(7, 2), (8, 1)] {
        let response = goto_type_definition(&backend, &uri, line, 18)
            .await
            .expect("no type definition");
        assert_single_location(response, declared);
    }
}

#[tokio::test]
async fn test_property_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                        // 0
        "class Address {\n",              // 1
        "    public string $city;\n",     // 2
        "}\n",                            // 3
        "class User {\n",                 // 4
        "    public Address $address;\n", // 5
        "}\n",                            // 6
        "function test(User $user) {\n",  // 7
        "    $user->address;\n",          // 8
        "}\n",                            // 9
    );
    open_php(&backend, &uri, text).await;

    // Cursor on address property access (line 8)
    let result = goto_type_definition(&backend, &uri, 8, 12).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for ->address"
    );
    assert_single_location(result.unwrap(), 1); // Address class on line 1
}

#[tokio::test]
async fn test_property_type_definition_through_type_arguments() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                              // 0
        "class Payload {}\n",                                   // 1
        "/** @template T */\n",                                 // 2
        "class Box {\n",                                        // 3
        "    /** @var T */\n",                                  // 4
        "    public $value;\n",                                 // 5
        "    /** @return T */\n",                               // 6
        "    public function get() { return $this->value; }\n", // 7
        "}\n",                                                  // 8
        "/** @param Box<Payload> $box */\n",                    // 9
        "function f(Box $box): void {\n",                       // 10
        "    $box->value;\n",                                   // 11
        "    $box->get();\n",                                   // 12
        "}\n",                                                  // 13
    );
    open_php(&backend, &uri, text).await;

    let result = goto_type_definition(&backend, &uri, 11, 12).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for ->value"
    );
    assert_single_location(result.unwrap(), 1);

    let result = goto_type_definition(&backend, &uri, 12, 12).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for ->get()"
    );
    assert_single_location(result.unwrap(), 1);
}

// ─── self / static / parent ─────────────────────────────────────────────────

#[tokio::test]
async fn test_self_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                       // 0
        "class Widget {\n",                              // 1
        "    public static function create(): self {\n", // 2
        "        return new self();\n",                  // 3
        "    }\n",                                       // 4
        "}\n",                                           // 5
    );
    open_php(&backend, &uri, text).await;

    // Cursor on `self` in `new self()` (line 3)
    let result = goto_type_definition(&backend, &uri, 3, 20).await;
    assert!(result.is_some(), "Should resolve type definition for self");
    assert_single_location(result.unwrap(), 1); // Widget on line 1
}

#[tokio::test]
async fn test_parent_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                // 0
        "class Base {\n",                         // 1
        "    public function hello(): void {}\n", // 2
        "}\n",                                    // 3
        "class Child extends Base {\n",           // 4
        "    public function test(): void {\n",   // 5
        "        parent::hello();\n",             // 6
        "    }\n",                                // 7
        "}\n",                                    // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on `parent` (line 6)
    let result = goto_type_definition(&backend, &uri, 6, 10).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for parent"
    );
    assert_single_location(result.unwrap(), 1); // Base on line 1
}

// ─── Class Reference ────────────────────────────────────────────────────────

#[tokio::test]
async fn test_class_reference_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                              // 0
        "class Foo {\n",                        // 1
        "    public function bar(): void {}\n", // 2
        "}\n",                                  // 3
        "function test(Foo $f) {\n",            // 4
        "}\n",                                  // 5
    );
    open_php(&backend, &uri, text).await;

    // Cursor on Foo type hint in function parameter (line 4, char 15)
    let result = goto_type_definition(&backend, &uri, 4, 15).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for class reference Foo"
    );
    assert_single_location(result.unwrap(), 1); // Foo on line 1
}

// ─── Function Call Return Type ──────────────────────────────────────────────

#[tokio::test]
async fn test_function_call_return_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                          // 0
        "class Config {\n",                 // 1
        "    public string $value;\n",      // 2
        "}\n",                              // 3
        "/** @return Config */\n",          // 4
        "function getConfig(): Config {\n", // 5
        "    return new Config();\n",       // 6
        "}\n",                              // 7
        "function test() {\n",              // 8
        "    getConfig();\n",               // 9
        "}\n",                              // 10
    );
    open_php(&backend, &uri, text).await;

    // Cursor on getConfig() call (line 9)
    let result = goto_type_definition(&backend, &uri, 9, 7).await;
    assert!(
        result.is_some(),
        "Should resolve type definition for getConfig()"
    );
    assert_single_location(result.unwrap(), 1); // Config class on line 1
}

// ─── Scalars return None ────────────────────────────────────────────────────

#[tokio::test]
async fn test_scalar_type_returns_none() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                // 0
        "function test() {\n",    // 1
        "    $name = 'hello';\n", // 2
        "    $name;\n",           // 3
        "}\n",                    // 4
    );
    open_php(&backend, &uri, text).await;

    // $name is a string — no class to jump to.
    let result = goto_type_definition(&backend, &uri, 3, 5).await;
    assert!(
        result.is_none(),
        "Scalar type should not produce a type definition"
    );
}

// ─── Nullable type ──────────────────────────────────────────────────────────

#[tokio::test]
async fn test_nullable_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                     // 0
        "class Token {\n",                             // 1
        "    public string $value;\n",                 // 2
        "}\n",                                         // 3
        "class Parser {\n",                            // 4
        "    public function nextToken(): ?Token {\n", // 5
        "        return null;\n",                      // 6
        "    }\n",                                     // 7
        "}\n",                                         // 8
        "function test(Parser $p) {\n",                // 9
        "    $p->nextToken();\n",                      // 10
        "}\n",                                         // 11
    );
    open_php(&backend, &uri, text).await;

    // Cursor on nextToken() — return type is ?Token, should resolve to Token
    let result = goto_type_definition(&backend, &uri, 10, 9).await;
    assert!(result.is_some(), "Should resolve nullable type definition");
    assert_single_location(result.unwrap(), 1); // Token class on line 1
}

// ─── Union type → multiple locations ────────────────────────────────────────

#[tokio::test]
async fn test_union_type_multiple_locations() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                  // 0
        "class Cat {\n",                            // 1
        "    public function meow(): void {}\n",    // 2
        "}\n",                                      // 3
        "class Dog {\n",                            // 4
        "    public function bark(): void {}\n",    // 5
        "}\n",                                      // 6
        "class Shelter {\n",                        // 7
        "    /** @return Cat|Dog */\n",             // 8
        "    public function adopt(): Cat|Dog {\n", // 9
        "        return new Cat();\n",              // 10
        "    }\n",                                  // 11
        "}\n",                                      // 12
        "function test(Shelter $s) {\n",            // 13
        "    $s->adopt();\n",                       // 14
        "}\n",                                      // 15
    );
    open_php(&backend, &uri, text).await;

    // Cursor on adopt() — return type is Cat|Dog
    let result = goto_type_definition(&backend, &uri, 14, 9).await;
    assert!(result.is_some(), "Should resolve union type definition");
    assert_multiple_locations(result.unwrap(), &[1, 4]); // Cat on line 1, Dog on line 4
}

// ─── Cross-file type definition via PSR-4 ───────────────────────────────────

#[tokio::test]
async fn test_cross_file_type_definition() {
    let (backend, _dir) = create_psr4_workspace(
        r#"{
            "autoload": {
                "psr-4": {
                    "App\\": "src/"
                }
            }
        }"#,
        &[(
            "src/Models/User.php",
            concat!(
                "<?php\n",
                "namespace App\\Models;\n",
                "\n",
                "class User {\n",
                "    public string $email;\n",
                "}\n",
            ),
        )],
    );

    let uri = Uri::parse("file:///test_consumer.php").unwrap();
    let text = concat!(
        "<?php\n",                                        // 0
        "namespace App;\n",                               // 1
        "use App\\Models\\User;\n",                       // 2
        "\n",                                             // 3
        "class UserService {\n",                          // 4
        "    public function find(User $user): void {\n", // 5
        "        $user;\n",                               // 6
        "    }\n",                                        // 7
        "}\n",                                            // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $user in method body (line 6) — type is User from cross-file
    let result = goto_type_definition(&backend, &uri, 6, 9).await;
    assert!(
        result.is_some(),
        "Should resolve cross-file type definition for User"
    );

    match result.unwrap() {
        TypeDefinitionResponse::Definition(Definition::Location(loc)) => {
            let path = loc.uri.to_file_path().unwrap();
            assert!(
                path.ends_with("src/Models/User.php"),
                "Should point to src/Models/User.php, got: {:?}",
                path
            );
        }
        other => {
            panic!("Expected Scalar response, got {:?}", other);
        }
    }
}

// ─── Docblock @var type definition ──────────────────────────────────────────

#[tokio::test]
async fn test_docblock_var_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                        // 0
        "class Order {\n",                // 1
        "    public int $total;\n",       // 2
        "}\n",                            // 3
        "function test() {\n",            // 4
        "    /** @var Order $order */\n", // 5
        "    $order = getOrder();\n",     // 6
        "    $order;\n",                  // 7
        "}\n",                            // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $order (line 7)
    let result = goto_type_definition(&backend, &uri, 7, 5).await;
    assert!(result.is_some(), "Should resolve @var type definition");
    assert_single_location(result.unwrap(), 1); // Order on line 1
}

// ─── Foreach variable type definition ───────────────────────────────────────

#[tokio::test]
async fn test_foreach_variable_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                             // 0
        "class Item {\n",                                      // 1
        "    public string $name;\n",                          // 2
        "}\n",                                                 // 3
        "class Cart {\n",                                      // 4
        "    /** @param Item[] $items */\n",                   // 5
        "    public function process(array $items): void {\n", // 6
        "        foreach ($items as $item) {\n",               // 7
        "            $item;\n",                                // 8
        "        }\n",                                         // 9
        "    }\n",                                             // 10
        "}\n",                                                 // 11
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $item in the foreach body (line 8)
    let result = goto_type_definition(&backend, &uri, 8, 13).await;
    assert!(
        result.is_some(),
        "Should resolve foreach variable type definition"
    );
    assert_single_location(result.unwrap(), 1); // Item on line 1
}

// ─── Static method return type ──────────────────────────────────────────────

#[tokio::test]
async fn test_static_method_return_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                              // 0
        "class Connection {\n",                                 // 1
        "    public function query(): void {}\n",               // 2
        "}\n",                                                  // 3
        "class DB {\n",                                         // 4
        "    public static function connect(): Connection {\n", // 5
        "        return new Connection();\n",                   // 6
        "    }\n",                                              // 7
        "}\n",                                                  // 8
        "function test() {\n",                                  // 9
        "    DB::connect();\n",                                 // 10
        "}\n",                                                  // 11
    );
    open_php(&backend, &uri, text).await;

    // Cursor on connect() static call (line 10)
    let result = goto_type_definition(&backend, &uri, 10, 8).await;
    assert!(
        result.is_some(),
        "Should resolve static method return type definition"
    );
    assert_single_location(result.unwrap(), 1); // Connection on line 1
}

// ─── No type definition for class/member declarations ───────────────────────

#[tokio::test]
async fn test_class_declaration_returns_none() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",       // 0
        "class Foo {\n", // 1
        "}\n",           // 2
    );
    open_php(&backend, &uri, text).await;

    // Cursor on the `Foo` class declaration name (line 1, char 7)
    let result = goto_type_definition(&backend, &uri, 1, 7).await;
    assert!(
        result.is_none(),
        "Class declaration should not produce a type definition"
    );
}

// ─── Chained method call type definition ────────────────────────────────────

#[tokio::test]
async fn test_chained_method_return_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                  // 0
        "class Builder {\n",                        // 1
        "    public function where(): Builder {\n", // 2
        "        return $this;\n",                  // 3
        "    }\n",                                  // 4
        "    public function first(): Builder {\n", // 5
        "        return $this;\n",                  // 6
        "    }\n",                                  // 7
        "}\n",                                      // 8
        "function test(Builder $b) {\n",            // 9
        "    $b->where();\n",                       // 10
        "}\n",                                      // 11
    );
    open_php(&backend, &uri, text).await;

    // Cursor on where() — return type is Builder
    let result = goto_type_definition(&backend, &uri, 10, 9).await;
    assert!(
        result.is_some(),
        "Should resolve chained method return type definition"
    );
    assert_single_location(result.unwrap(), 1); // Builder on line 1
}

// ─── Method returning self/static ───────────────────────────────────────────

#[tokio::test]
async fn test_method_returning_self_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                             // 0
        "class Fluent {\n",                    // 1
        "    public function set(): self {\n", // 2
        "        return $this;\n",             // 3
        "    }\n",                             // 4
        "}\n",                                 // 5
        "function test(Fluent $f) {\n",        // 6
        "    $f->set();\n",                    // 7
        "}\n",                                 // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on set() — return type is self, should resolve to Fluent
    let result = goto_type_definition(&backend, &uri, 7, 9).await;
    assert!(
        result.is_some(),
        "Should resolve self return type to Fluent"
    );
    assert_single_location(result.unwrap(), 1); // Fluent on line 1
}

// ─── Union type with scalars filtered ───────────────────────────────────────

#[tokio::test]
async fn test_union_with_scalar_filters_scalars() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                              // 0
        "class ErrorResult {\n",                                // 1
        "    public string $message;\n",                        // 2
        "}\n",                                                  // 3
        "class Handler {\n",                                    // 4
        "    /** @return string|ErrorResult */\n",              // 5
        "    public function handle(): string|ErrorResult {\n", // 6
        "        return '';\n",                                 // 7
        "    }\n",                                              // 8
        "}\n",                                                  // 9
        "function test(Handler $h) {\n",                        // 10
        "    $h->handle();\n",                                  // 11
        "}\n",                                                  // 12
    );
    open_php(&backend, &uri, text).await;

    // Cursor on handle() — return type is string|ErrorResult, only ErrorResult should remain
    let result = goto_type_definition(&backend, &uri, 11, 9).await;
    assert!(
        result.is_some(),
        "Should resolve union type with scalar filtered"
    );
    assert_single_location(result.unwrap(), 1); // ErrorResult on line 1
}

// ─── Catch variable type definition ─────────────────────────────────────────

#[tokio::test]
async fn test_catch_variable_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                                  // 0
        "class AppException extends Exception {\n", // 1 (note: Exception may not be defined in test)
        "    public function getContext(): array { return []; }\n", // 2
        "}\n",                                      // 3
        "function test() {\n",                      // 4
        "    try {\n",                              // 5
        "        throw new AppException();\n",      // 6
        "    } catch (AppException $e) {\n",        // 7
        "        $e;\n",                            // 8
        "    }\n",                                  // 9
        "}\n",                                      // 10
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $e in catch body (line 8)
    let result = goto_type_definition(&backend, &uri, 8, 9).await;
    assert!(
        result.is_some(),
        "Should resolve catch variable type definition"
    );
    assert_single_location(result.unwrap(), 1); // AppException on line 1
}

// ─── Parameter type definition ──────────────────────────────────────────────

#[tokio::test]
async fn test_parameter_type_definition() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///test.php").unwrap();
    let text = concat!(
        "<?php\n",                                                // 0
        "class Request {\n",                                      // 1
        "    public function input(): string { return ''; }\n",   // 2
        "}\n",                                                    // 3
        "class Controller {\n",                                   // 4
        "    public function handle(Request $request): void {\n", // 5
        "        $request;\n",                                    // 6
        "    }\n",                                                // 7
        "}\n",                                                    // 8
    );
    open_php(&backend, &uri, text).await;

    // Cursor on $request in the method body (line 6)
    let result = goto_type_definition(&backend, &uri, 6, 9).await;
    assert!(result.is_some(), "Should resolve parameter type definition");
    assert_single_location(result.unwrap(), 1); // Request on line 1
}

#[tokio::test]
async fn param_closure_this_union_navigation() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///closure_union_navigation.php").unwrap();
    let content = "<?php\nclass FirstContext {}\nclass SecondContext {}\n/** @param-closure-this FirstContext|SecondContext $callback */\nfunction bindContext(\\Closure $callback): void {}\nbindContext(function () { $this; });\n";
    open_php(&backend, &uri, content).await;
    let response = goto_type_definition(&backend, &uri, 5, 27).await.unwrap();
    assert_multiple_locations(response, &[1, 2]);
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri },
                position: Position::new(5, 27),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
        .await
        .unwrap()
        .unwrap();
    let DefinitionResponse::Definition(Definition::LocationList(locs)) = response else {
        panic!("expected location list, got {response:?}");
    };
    let mut lines: Vec<u32> = locs.iter().map(|l| l.range.start.line).collect();
    lines.sort();
    assert_eq!(lines, vec![1, 2]);
}

/// A static closure has no `$this`, so neither navigation goes anywhere
/// from it: not to the class a `@param-closure-this` parameter would bind,
/// and not to the enclosing class.  Without `static` both reach the class
/// `$this` is.
#[tokio::test]
async fn this_in_static_closure_navigates_nowhere() {
    for (closure, class_line) in [
        ("bindContext(static function () { $this; });", 1),
        ("$f = static fn () => $this;", 4),
    ] {
        for is_static in [true, false] {
            let closure = if is_static {
                closure.to_string()
            } else {
                closure.replace("static ", "")
            };
            let backend = create_test_backend();
            let uri = Uri::parse("file:///static_closure_navigation.php").unwrap();
            let content = format!(
                "<?php\nclass Bound {{}}\n/** @param-closure-this Bound $callback */\nfunction bindContext(\\Closure $callback): void {{}}\nclass Host {{\n    public function run(): void {{\n        {closure}\n    }}\n}}\n"
            );
            open_php(&backend, &uri, &content).await;
            let character = 8 + closure.find("$this").unwrap() as u32 + 1;
            let type_definition = goto_type_definition(&backend, &uri, 6, character).await;
            let definition = backend
                .goto_definition(DefinitionParams {
                    text_document_position_params: TextDocumentPositionParams {
                        text_document: TextDocumentIdentifier { uri },
                        position: Position::new(6, character),
                    },
                    work_done_progress_params: Default::default(),
                    partial_result_params: Default::default(),
                })
                .await
                .unwrap();
            let definition_lines: Vec<u32> = definition_locations(definition)
                .iter()
                .map(|location| location.range.start.line)
                .collect();
            if is_static {
                assert!(type_definition.is_none(), "{closure}: {type_definition:?}");
                assert!(
                    definition_lines.is_empty(),
                    "{closure}: {definition_lines:?}"
                );
            } else {
                assert_single_location(type_definition.unwrap(), class_line);
                assert_eq!(definition_lines, vec![class_line], "{closure}");
            }
        }
    }
}

/// A static method has no `$this`, so neither navigation goes anywhere from
/// it, nor from a closure written in it that nothing binds, while one that
/// a `@param-closure-this` parameter binds reaches the class it binds.
/// Without `static` an unbound `$this` is the enclosing class.
#[tokio::test]
async fn this_in_static_method_navigates_nowhere() {
    const BOUND_LINE: u32 = 1;
    const HOST_LINE: u32 = 4;
    for (statement, bound) in [
        ("$this;", false),
        ("$f = function () { $this; };", false),
        ("bindContext(function () { $this; });", true),
    ] {
        for is_static in [true, false] {
            let modifier = if is_static { "static " } else { "" };
            let backend = create_test_backend();
            let uri = Uri::parse("file:///static_method_navigation.php").unwrap();
            let content = format!(
                "<?php\nclass Bound {{}}\n/** @param-closure-this Bound $callback */\nfunction bindContext(\\Closure $callback): void {{}}\nclass Host {{\n    public {modifier}function run(): void {{\n        {statement}\n    }}\n}}\n"
            );
            open_php(&backend, &uri, &content).await;
            let character = 8 + statement.find("$this").unwrap() as u32 + 1;
            let type_definition = goto_type_definition(&backend, &uri, 6, character).await;
            let definition_lines: Vec<u32> =
                definition_locations(goto_definition_at(&backend, &uri, 6, character).await)
                    .iter()
                    .map(|location| location.range.start.line)
                    .collect();
            let expected = if bound {
                Some(BOUND_LINE)
            } else {
                (!is_static).then_some(HOST_LINE)
            };
            match expected {
                Some(line) => {
                    assert_single_location(type_definition.unwrap(), line);
                    assert_eq!(definition_lines, vec![line], "{statement}");
                }
                None => {
                    assert!(
                        type_definition.is_none(),
                        "{statement}: {type_definition:?}"
                    );
                    assert!(
                        definition_lines.is_empty(),
                        "{statement}: {definition_lines:?}"
                    );
                }
            }
        }
    }
}

/// `$this` named by `compact('this')` is the same `$this` the keyword is:
/// what a `@param-closure-this` call binds the closure to, in a static
/// method or not, and nothing in a static method itself.
#[tokio::test]
async fn compact_this_navigates_where_this_does() {
    const BOUND_LINE: u32 = 1;
    const HOST_LINE: u32 = 4;
    for (modifier, expected) in [("static ", None), ("", Some(HOST_LINE))] {
        for (line, expected) in [(6, Some(BOUND_LINE)), (7, expected)] {
            let backend = create_test_backend();
            let uri = Uri::parse("file:///compact_this_navigation.php").unwrap();
            let content = format!(
                "<?php\nclass Bound {{}}\n/** @param-closure-this Bound $callback */\nfunction bindContext(\\Closure $callback): void {{}}\nclass Host {{\n    public {modifier}function run(): void {{\n        bindContext(function () {{ compact('this'); }});\n        compact('this');\n    }}\n}}\n"
            );
            open_php(&backend, &uri, &content).await;
            // Inside `this` in `compact('this')`.
            let character = content
                .lines()
                .nth(line as usize)
                .unwrap()
                .find("'this'")
                .unwrap() as u32
                + 2;
            let type_definition = goto_type_definition(&backend, &uri, line, character).await;
            match expected {
                Some(class_line) => {
                    let type_definition = type_definition
                        .unwrap_or_else(|| panic!("line {line} ({modifier}): no type definition"));
                    assert_single_location(type_definition, class_line);
                }
                None => assert!(
                    type_definition.is_none(),
                    "line {line} ({modifier}): {type_definition:?}"
                ),
            }
        }
    }
}

/// A label's type definition is the type of the parameter it fills, so
/// "go to type definition" on `widget:` lands on the class the callee
/// declares the parameter as taking.
#[tokio::test]
async fn a_named_argument_defines_the_type_its_parameter_takes() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///label_type_definition.php").unwrap();
    let text = concat!(
        "<?php\n",
        "class Widget {}\n",
        "class Registry\n",
        "{\n",
        "    public function register(Widget $widget): void {}\n",
        "}\n",
        "\n",
        "(new Registry())->register(widget: new Widget());\n",
    );
    open_php(&backend, &uri, text).await;

    let response = goto_type_definition(&backend, &uri, 7, 32)
        .await
        .expect("a label's parameter has a type to define");
    let location = assert_single_location(response, 1);
    assert_eq!(location.uri, uri);
}

/// An anonymous class has no name to look up, so the type of `$this`
/// inside it or of a variable holding it, and the definition of `$this`
/// and `self` inside it, lead to its `new class` expression.  The first
/// class in the file has an argument list spanning lines and a nested
/// anonymous class in it, so the match is by position, not by the
/// nearest `new`.
#[tokio::test]
async fn anonymous_class_type_is_its_new_class_expression() {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///anonymous_type_definition.php").unwrap();
    let text = concat!(
        "<?php\n",
        "namespace App;\n",
        "\n",
        "$made = new class(\n",
        "    new class {},\n",
        ") {\n",
        "    public function read(): void {\n",
        "        $this;\n",
        "        self::class;\n",
        "    }\n",
        "};\n",
        "$made;\n",
    );
    open_php(&backend, &uri, text).await;

    for (line, character) in [(7, 10), (11, 2)] {
        let response = goto_type_definition(&backend, &uri, line, character)
            .await
            .unwrap_or_else(|| panic!("line {line}: no type definition"));
        let location = assert_single_location(response, 3);
        assert_eq!(location.range.start.character, 8, "line {line}");
    }

    for (line, character) in [(7, 10), (8, 10)] {
        let locations =
            definition_locations(goto_definition_at(&backend, &uri, line, character).await);
        assert_eq!(locations.len(), 1, "line {line}: {locations:?}");
        assert_eq!(locations[0].range.start, Position::new(3, 8), "line {line}");
    }
}
