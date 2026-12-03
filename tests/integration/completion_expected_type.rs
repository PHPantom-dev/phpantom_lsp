//! Completion of the values the expected type allows: the cases of an
//! enum an argument takes, the cases or literals a `match` arm can still
//! cover, and only static properties after `::$`.

use crate::common::{complete_at, create_test_backend};
use tower_lsp_server::gen_lsp_types::*;

/// Complete at the `<|>` marker in `text`.
async fn complete_marked(text: &str) -> Vec<CompletionItem> {
    let backend = create_test_backend();
    let uri = Uri::parse("file:///expected_type.php").unwrap();
    let offset = text.find("<|>").expect("a cursor marker");
    let before = &text[..offset];
    let line = before.matches('\n').count() as u32;
    let character = before.rsplit('\n').next().unwrap().len() as u32;
    let source = format!("{}{}", before, &text[offset + 3..]);
    complete_at(&backend, &uri, &source, line, character).await
}

/// The labels of the items ranked ahead of every other name.
fn values(items: &[CompletionItem]) -> Vec<&str> {
    let mut values: Vec<&CompletionItem> = items
        .iter()
        .filter(|i| i.sort_text.as_deref().is_some_and(|s| s.starts_with("00_")))
        .collect();
    values.sort_by(|a, b| a.sort_text.cmp(&b.sort_text));
    values.iter().map(|i| i.label.as_str()).collect()
}

fn item<'a>(items: &'a [CompletionItem], label: &str) -> &'a CompletionItem {
    items
        .iter()
        .find(|i| i.label == label)
        .unwrap_or_else(|| panic!("no `{label}` among {:?}", values(items)))
}

const GENRE: &str = "enum Genre { case Fiction; case Poetry; case Drama; }\n";

#[tokio::test]
async fn enum_argument_offers_its_cases_first() {
    let items = complete_marked(&format!(
        "<?php\n{GENRE}function paint(Genre $g) {{}}\npaint(<|>);\n"
    ))
    .await;
    assert_eq!(
        values(&items),
        ["Genre::Fiction", "Genre::Poetry", "Genre::Drama"]
    );
    let first = item(&items, "Genre::Fiction");
    assert_eq!(first.kind, Some(CompletionItemKind::EnumMember));
    assert!(first.additional_text_edits.is_none());
    let named = items.iter().find(|i| i.label.starts_with("g:")).unwrap();
    assert!(first.sort_text < named.sort_text);
}

#[tokio::test]
async fn enum_argument_by_name_nullable_and_method() {
    let items = complete_marked(&format!(
        "<?php\n{GENRE}class Shelf {{ public function put(int $n, ?Genre $g = null) {{}} }}\n(new Shelf)->put(g: <|>);\n"
    ))
    .await;
    assert_eq!(
        values(&items),
        ["Genre::Fiction", "Genre::Poetry", "Genre::Drama"]
    );

    let items = complete_marked(&format!(
        "<?php\n{GENRE}class Shelf {{ public function put(int $n, ?Genre $g = null) {{}} }}\n(new Shelf)->put(1, Po<|>);\n"
    ))
    .await;
    assert!(values(&items).contains(&"Genre::Poetry"));
}

#[tokio::test]
async fn enum_argument_from_another_namespace_is_imported() {
    let items = complete_marked(concat!(
        "<?php\n",
        "namespace Library { enum Genre { case Fiction; } function paint(Genre $g) {} }\n",
        "namespace App {\n",
        "use function Library\\paint;\n",
        "paint(<|>);\n",
        "}\n",
    ))
    .await;
    let case = item(&items, "Genre::Fiction");
    let edits = case.additional_text_edits.as_ref().expect("an import");
    assert!(
        edits[0].new_text.contains("use Library\\Genre;"),
        "{:?}",
        edits
    );
}

#[tokio::test]
async fn enum_argument_through_an_imported_namespace() {
    let items = complete_marked(concat!(
        "<?php\n",
        "namespace Library\\Kinds { enum Genre { case Fiction; } function paint(Genre $g) {} }\n",
        "namespace App {\n",
        "use Library\\Kinds;\n",
        "Kinds\\paint(<|>);\n",
        "}\n",
    ))
    .await;
    let case = item(&items, "Kinds\\Genre::Fiction");
    assert!(case.additional_text_edits.is_none());
}

#[tokio::test]
async fn enum_argument_whose_short_name_is_taken_is_qualified() {
    let items = complete_marked(concat!(
        "<?php\n",
        "namespace Library { enum Genre { case Fiction; } function paint(Genre $g) {} }\n",
        "namespace Other { class Genre {} }\n",
        "namespace App {\n",
        "use Other\\Genre;\n",
        "use function Library\\paint;\n",
        "paint(<|>);\n",
        "}\n",
    ))
    .await;
    let case = item(&items, "\\Library\\Genre::Fiction");
    assert!(case.additional_text_edits.is_none());
}

#[tokio::test]
async fn literal_union_argument_offers_its_values() {
    let items = complete_marked(concat!(
        "<?php\n",
        "/** @param 'asc'|'desc' $direction */\n",
        "function arrange(string $direction) {}\n",
        "arrange(<|>);\n",
    ))
    .await;
    assert_eq!(values(&items), ["'asc'", "'desc'"]);
}

#[tokio::test]
async fn nothing_for_a_plain_argument_or_after_an_operator() {
    let items = complete_marked("<?php\nfunction f(int $n) {}\nf(<|>);\n").await;
    assert!(values(&items).is_empty(), "{:?}", values(&items));

    let items = complete_marked(&format!(
        "<?php\n{GENRE}function paint(Genre $g) {{}}\npaint($x ?? <|>);\n"
    ))
    .await;
    assert!(values(&items).is_empty(), "{:?}", values(&items));
}

#[tokio::test]
async fn match_offers_the_uncovered_cases() {
    let items = complete_marked(&format!(
        concat!(
            "<?php\n{}",
            "function f(Genre $g) {{\n",
            "    return match ($g) {{\n",
            "        Genre::Fiction => 1,\n",
            "        <|>\n",
            "    }};\n",
            "}}\n",
        ),
        GENRE
    ))
    .await;
    assert_eq!(values(&items), ["Genre::Poetry", "Genre::Drama"]);
    assert_eq!(
        item(&items, "Genre::Poetry").detail.as_deref(),
        Some("Unmatched value")
    );
}

#[tokio::test]
async fn match_offers_cases_while_typing_a_prefix() {
    let items = complete_marked(&format!(
        concat!(
            "<?php\n{}",
            "function f(Genre $g) {{\n",
            "    return match ($g) {{\n",
            "        Genre::Fiction, Genre::Drama => 1,\n",
            "        Gen<|>\n",
            "    }};\n",
            "}}\n",
        ),
        GENRE
    ))
    .await;
    assert_eq!(values(&items), ["Genre::Poetry"]);
}

#[tokio::test]
async fn match_over_a_literal_union() {
    let items = complete_marked(concat!(
        "<?php\n",
        "/** @param 'draft'|'published'|'archived' $status */\n",
        "function f(string $status) {\n",
        "    return match ($status) {\n",
        "        \"draft\" => 1,\n",
        "        <|>\n",
        "    };\n",
        "}\n",
    ))
    .await;
    assert_eq!(values(&items), ["'published'", "'archived'"]);
}

#[tokio::test]
async fn nothing_in_a_match_arm_result() {
    let items = complete_marked(&format!(
        concat!(
            "<?php\n{}",
            "function f(Genre $g) {{\n",
            "    return match ($g) {{\n",
            "        Genre::Fiction => <|>\n",
            "    }};\n",
            "}}\n",
        ),
        GENRE
    ))
    .await;
    assert!(values(&items).is_empty(), "{:?}", values(&items));
}

#[tokio::test]
async fn static_dollar_offers_only_static_properties() {
    let items = complete_marked(concat!(
        "<?php\n",
        "class Book {\n",
        "    public static $count = 0;\n",
        "    public static string $title = '';\n",
        "    const MAX = 1;\n",
        "    public static function make() {}\n",
        "}\n",
        "Book::$<|>\n",
    ))
    .await;
    let mut labels: Vec<&str> = items.iter().map(|i| i.label.as_str()).collect();
    labels.sort();
    assert_eq!(labels, ["$count", "$title"]);
}
