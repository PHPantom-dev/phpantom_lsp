use crate::Backend;

/// A `belongsToMany` body with `->as(...)`, `->using(...)`, and
/// `->withPivot(...)` must populate `belongs_to_many_pivots`, with the
/// pivot class resolved to an FQN.
#[cfg(feature = "laravel")]
#[test]
fn parses_pivot_accessor_using_and_columns_from_relationship_body() {
    let backend = Backend::new_test();
    let uri = "file:///app/Models/User.php";
    let content = "<?php
namespace App\\Models;
use Illuminate\\Database\\Eloquent\\Model;
use Illuminate\\Database\\Eloquent\\Relations\\BelongsToMany;
class User extends Model {
/** @return BelongsToMany<Role, $this> */
public function roles(): BelongsToMany {
    return $this->belongsToMany(Role::class)->as('participation')->using(RoleUser::class)->withPivot('expires_at', 'active');
}
}
";
    backend.update_ast(uri, content);
    let classes = backend.symbols.uri_classes_index.read();
    let user = classes
        .get(uri)
        .and_then(|c| c.iter().find(|c| c.name == "User"))
        .expect("User class should be indexed");
    let pivots = &user
        .laravel()
        .expect("User should have Laravel metadata")
        .belongs_to_many_pivots;
    assert_eq!(pivots.len(), 1, "one pivot relation, got: {pivots:?}");
    assert_eq!(pivots[0].method, "roles");
    assert_eq!(
        pivots[0].accessor,
        crate::types::PivotAccessor::Custom(crate::atom::atom("participation"))
    );
    assert_eq!(
        pivots[0].using.as_deref(),
        Some("App\\Models\\RoleUser"),
        "using() class should be resolved to an FQN"
    );
    assert_eq!(pivots[0].columns, vec!["expires_at", "active"]);
}

/// An opened model's imported `#[Table]` and `#[Connection]` attributes are
/// read through the file's imports, as the lazily loaded copy's are.
#[cfg(feature = "laravel")]
#[test]
fn reads_imported_table_and_connection_attributes() {
    let backend = Backend::new_test();
    let uri = "file:///app/Models/Flight.php";
    let content = "<?php
namespace App\\Models;
use Illuminate\\Database\\Eloquent\\Model;
use Illuminate\\Database\\Eloquent\\Attributes\\{Connection, Table};
#[Table('flight_records')]
#[Connection('archive')]
class Flight extends Model {}
";
    backend.update_ast(uri, content);
    let classes = backend.symbols.uri_classes_index.read();
    let flight = classes
        .get(uri)
        .and_then(|c| c.iter().find(|c| c.name == "Flight"))
        .expect("Flight class should be indexed");
    let laravel = flight
        .laravel()
        .expect("Flight should have Laravel metadata");
    assert_eq!(laravel.table_name.as_deref(), Some("flight_records"));
    assert_eq!(laravel.connection_name.as_deref(), Some("archive"));
}

#[cfg(feature = "laravel")]
#[test]
fn marks_dynamic_pivot_accessor_as_unknown() {
    let backend = Backend::new_test();
    let uri = "file:///app/Models/User.php";
    let content = "<?php
namespace App\\Models;
use Illuminate\\Database\\Eloquent\\Model;
use Illuminate\\Database\\Eloquent\\Relations\\BelongsToMany;
class User extends Model {
/** @return BelongsToMany<Role, $this> */
public function roles(string $accessor): BelongsToMany {
    return $this->belongsToMany(Role::class)->as($accessor);
}
}
";
    backend.update_ast(uri, content);
    let classes = backend.symbols.uri_classes_index.read();
    let user = classes
        .get(uri)
        .and_then(|c| c.iter().find(|c| c.name == "User"))
        .expect("User class should be indexed");
    let pivot = user
        .laravel()
        .and_then(|laravel| laravel.belongs_to_many_pivots.first())
        .expect("dynamic as() should still record pivot metadata");
    assert_eq!(pivot.accessor, crate::types::PivotAccessor::Unknown);
}

/// An unclosed call swallows the `}` of the braced `namespace` block it
/// is in, which the parser then drops whole.  The block's namespace,
/// imports and declarations are still indexed, and the syntax errors
/// reported are those of the text as written.
#[test]
fn an_unclosed_call_keeps_its_braced_namespace_block_indexed() {
    let backend = Backend::new_test();
    let uri = "file:///blocks.php";
    backend.update_ast(
        uri,
        concat!(
            "<?php\n",
            "namespace Lib {\n",
            "    function greet(string $name): void {}\n",
            "}\n",
            "namespace App {\n",
            "    use function Lib\\greet;\n",
            "    class Widget {}\n",
            "    function wave(): void {}\n",
            "    greet(\n",
            "}\n",
        ),
    );

    let spans = backend.namespace_spans_for_uri(uri);
    let names: Vec<_> = spans.iter().map(|s| s.namespace.as_deref()).collect();
    assert_eq!(names, [Some("Lib"), Some("App")]);
    assert_eq!(
        spans[1]
            .symbol_imports
            .functions
            .get("greet")
            .map(String::as_str),
        Some("Lib\\greet")
    );

    let classes = backend.symbols.uri_classes_index.read();
    let widget = classes
        .get(uri)
        .and_then(|c| c.iter().find(|c| c.name == "Widget"))
        .expect("Widget is indexed");
    assert_eq!(widget.file_namespace.as_deref(), Some("App"));
    drop(classes);
    assert!(
        backend
            .symbols
            .global_functions
            .read()
            .contains_key("App\\wave")
    );

    let errors = backend.file_state(uri).unwrap().parse_errors.clone();
    assert!(
        errors
            .iter()
            .any(|(message, _, _)| message.ends_with("Unexpected end of file, expected '}'")),
        "the block's missing `}}` is still reported: {errors:?}"
    );
}

#[test]
fn a_constant_removed_before_the_php_version_is_not_published() {
    let backend = Backend::new_test();
    backend.set_php_version(crate::types::PhpVersion::new(8, 0));
    backend.update_ast(
        "file:///standard_defines.php",
        "<?php\ndefine('ASSERT_ACTIVE', 1);\n/**\n * @removed 8.0\n */\ndefine('ASSERT_QUIET_EVAL', 5);\n",
    );

    let defines = backend.symbols.global_defines.read();
    assert!(defines.contains_key("ASSERT_ACTIVE"));
    assert!(!defines.contains_key("ASSERT_QUIET_EVAL"));
}
