use crate::common::{
    apply_edits, collect_diagnostics_with, create_test_backend, extract_edits, find_action,
    get_code_actions_at, message_text,
};
use phpantom_lsp::Backend;
use tower_lsp_server::gen_lsp_types::*;

const URI: &str = "file:///test.php";

fn collect(php: &str) -> Vec<Diagnostic> {
    collect_diagnostics_with(
        &create_test_backend(),
        php,
        Backend::collect_incompatible_method_tag_diagnostics,
    )
}

fn messages(php: &str) -> Vec<String> {
    collect(php)
        .iter()
        .map(|d| message_text(&d.message).to_string())
        .collect()
}

/// The parts of the framework the query-factory and `SoftDeletes` tags
/// redeclare, as Laravel 11.15 and later declare them.
const FRAMEWORK: &str = r#"<?php
namespace Illuminate\Database\Eloquent {
    abstract class Model {
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public static function query() {}
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public function newQuery() {}
        /** @return \Illuminate\Database\Eloquent\Builder<static> */
        public function newModelQuery() {}
    }
    /** @template TModel of \Illuminate\Database\Eloquent\Model */
    class Builder {}
    /**
     * @method static \Illuminate\Database\Eloquent\Builder<static> withTrashed(bool $withTrashed = true)
     * @method static \Illuminate\Database\Eloquent\Builder<static> onlyTrashed()
     */
    trait SoftDeletes {}
}
"#;

fn with_framework(models: &str) -> String {
    format!("{FRAMEWORK}{models}")
}

#[test]
fn ide_helper_query_tags_are_reported() {
    let php = with_framework(
        r#"namespace App {
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;

    /**
     * @property int $id
     * @method static Builder|User newModelQuery()
     * @method static Builder<static>|User newQuery()
     * @method static Builder|User query()
     */
    class User extends Model {}
}
"#,
    );
    let diags = collect(&php);
    assert_eq!(diags.len(), 3, "{diags:?}");
    for diag in &diags {
        assert_eq!(diag.severity, Some(DiagnosticSeverity::Warning));
        assert_eq!(
            diag.code,
            Some(Code::String("incompatible_method_tag".to_string()))
        );
        let message = message_text(&diag.message);
        assert!(
            message.contains("Illuminate\\Database\\Eloquent\\Model::"),
            "{message}"
        );
        assert!(message.contains("write_query_methods"), "{message}");
        assert!(message.contains("Remove the tag"), "{message}");
    }
    let query = message_text(&diags[2].message);
    assert!(query.starts_with("@method query() returns "), "{query}");
}

#[test]
fn soft_deletes_tags_are_checked_against_the_trait_tags() {
    let php = with_framework(
        r#"namespace App {
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;
    use Illuminate\Database\Eloquent\SoftDeletes;

    /**
     * @method static Builder<static>|Post withTrashed(bool $withTrashed = true)
     * @method static Builder<static>|Post onlyTrashed()
     */
    class Post extends Model {
        use SoftDeletes;
    }
}
"#,
    );
    let messages = messages(&php);
    assert_eq!(messages.len(), 2, "{messages:?}");
    assert!(
        messages[0].contains("Illuminate\\Database\\Eloquent\\SoftDeletes::withTrashed()"),
        "{messages:?}"
    );
    assert!(!messages[0].contains("write_query_methods"), "{messages:?}");
}

#[test]
fn a_tag_that_narrows_the_inherited_method_is_not_reported() {
    let php = with_framework(
        r#"namespace App {
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;

    /** @extends Builder<User> */
    class UserBuilder extends Builder {}

    /**
     * @method static UserBuilder query()
     * @method static Builder<User> newQuery()
     */
    class User extends Model {}
}
"#,
    );
    assert!(messages(&php).is_empty(), "{:?}", messages(&php));
}

#[test]
fn a_hand_written_tag_that_widens_a_parent_method_is_reported() {
    let php = r#"<?php
class Shape {}
class Circle extends Shape {}
class Square extends Shape {}

class Factory {
    public function make(): Circle { return new Circle(); }
}

/** @method Circle|Square make() */
class SquareFactory extends Factory {}
"#;
    let messages = messages(php);
    assert_eq!(messages.len(), 1, "{messages:?}");
    assert!(
        messages[0].contains("@method make() returns Circle|Square, which is not compatible with Factory::make(): Circle."),
        "{messages:?}"
    );
}

#[test]
fn a_tag_for_a_method_the_class_declares_is_not_checked() {
    let php = r#"<?php
class Factory {
    public function make(): int { return 1; }
}

/** @method string make() */
class Other extends Factory {
    public function make(): int { return 2; }
}
"#;
    assert!(messages(php).is_empty(), "{:?}", messages(php));
}

#[test]
fn a_tag_without_an_inherited_method_is_not_checked() {
    let php = r#"<?php
/** @method string|int anything() */
class Magic {
    public function __call($name, $args) {}
}
"#;
    assert!(messages(php).is_empty(), "{:?}", messages(php));
}

#[test]
fn a_tag_is_measured_against_the_parent_bound_by_extends() {
    let php = r#"<?php
class User {}

/** @template T */
abstract class Repository {
    /** @return T */
    public function find(int $id) {}
}

/**
 * @extends Repository<User>
 * @method User find(int $id)
 */
class UserRepository extends Repository {}

/** @method User find(int $id) */
class LooseRepository extends Repository {}
"#;
    assert!(messages(php).is_empty(), "{:?}", messages(php));
}

#[test]
fn an_incomparable_tag_is_reported_without_offering_removal() {
    let php = r#"<?php
class Circle {}
class Square {}

class Factory {
    public function make(): Circle { return new Circle(); }
}

/** @method Square make() */
class SquareFactory extends Factory {}
"#;
    let backend = create_test_backend();
    let diags = collect_diagnostics_with(
        &backend,
        php,
        Backend::collect_incompatible_method_tag_diagnostics,
    );
    assert_eq!(diags.len(), 1, "{diags:?}");
    assert!(
        !message_text(&diags[0].message).contains("Remove the tag"),
        "{diags:?}"
    );
    let actions = get_code_actions_at(&backend, URI, php, 9, 22);
    assert!(find_action(&actions, "Remove @method tag").is_none());
}

#[test]
fn quick_fix_removes_the_tag_line() {
    let php = with_framework(
        r#"namespace App {
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;

    /**
     * @property int $id
     * @method static Builder|User query()
     */
    class User extends Model {}
}
"#,
    );
    let backend = create_test_backend();
    backend.update_ast(URI, &php);
    let line = php
        .lines()
        .position(|l| l.contains("Builder|User query()"))
        .unwrap() as u32;
    let column = php
        .lines()
        .nth(line as usize)
        .unwrap()
        .find("query")
        .unwrap() as u32;
    let actions = get_code_actions_at(&backend, URI, &php, line, column + 1);
    let action = find_action(&actions, "Remove @method tag for query()")
        .unwrap_or_else(|| panic!("no removal offered: {actions:?}"));
    assert_eq!(action.kind, Some(CodeActionKind::QuickFix));
    let fixed = apply_edits(&php, &extract_edits(action));
    assert!(!fixed.contains("Builder|User query()"), "{fixed}");
    assert!(
        fixed.contains("     * @property int $id\n     */\n    class User"),
        "{fixed}"
    );
}

#[test]
fn fix_rule_removes_every_removable_tag() {
    let php = with_framework(
        r#"namespace App {
    use Illuminate\Database\Eloquent\Builder;
    use Illuminate\Database\Eloquent\Model;

    /**
     * @property int $id
     * @method static Builder|User newModelQuery()
     * @method static Builder<static>|User newQuery()
     * @method static Builder|User query()
     * @method static Builder|User whereId($value)
     */
    class User extends Model {}
}
"#,
    );
    let backend = create_test_backend();
    backend.update_ast(URI, &php);
    let (fixed, fixes) = phpantom_lsp::fix::fix_incompatible_method_tags(&backend, URI, &php);
    assert_eq!(fixes.len(), 3, "{fixed}");
    assert!(fixes.iter().all(|f| f.rule == "incompatible_method_tag"));
    assert!(
        fixed.contains(
            "     * @property int $id\n     * @method static Builder|User whereId($value)\n     */"
        ),
        "{fixed}"
    );
}
