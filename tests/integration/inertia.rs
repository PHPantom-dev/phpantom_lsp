//! Inertia pages: `Inertia::render()`, `inertia()` and `Route::inertia()`
//! against the page directories, and the props a render passes against the
//! props the page declares.

use crate::common::{
    LARAVEL_APP_COMPOSER, complete_labels_at, create_psr4_workspace, definitions_at,
    doc_change_edits_for_uri, find_action, get_code_actions_in_range, hover_on, messages_with_code,
    open_php_file,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A controller in `app/` whose one method runs `body`.
fn controller(body: &str) -> String {
    format!(
        "<?php\nnamespace App;\nuse Illuminate\\Support\\Facades\\Route;\nuse Inertia\\Inertia;\nclass PageController {{\n    public function show(): mixed {{\n        {body}\n    }}\n}}\n"
    )
}

/// The messages the slow pass reports on `uri` under `code`.
fn diagnostics(
    backend: &phpantom_lsp::Backend,
    uri: &Uri,
    content: &str,
    code: &str,
) -> Vec<String> {
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut diags);
    messages_with_code(&diags, code)
}

async fn workspace(
    body: &str,
    files: &[(&str, &str)],
) -> (phpantom_lsp::Backend, tempfile::TempDir, Uri, String) {
    let caller = controller(body);
    let mut all = files.to_vec();
    all.push(("app/PageController.php", &caller));
    let (backend, dir) = create_psr4_workspace(LARAVEL_APP_COMPOSER, &all);
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/PageController.php").await;
    (backend, dir, uri, caller)
}

#[tokio::test]
async fn an_inertia_page_is_checked_against_the_page_directories() {
    let (backend, _dir, uri, caller) = workspace(
        "Route::inertia('/about', 'About');\n        inertia('Users/Show');\n        return Inertia::render('Users/Index');",
        &[
            ("resources/js/Pages/About.vue", "<template></template>\n"),
            ("resources/js/Pages/Users/Index.vue", "<template></template>\n"),
        ],
    )
    .await;

    assert_eq!(
        diagnostics(&backend, &uri, &caller, "invalid_inertia_page"),
        vec!["Unknown Inertia page 'Users/Show'".to_string()]
    );
    let found = definitions_at(&backend, &uri, &caller, "Users/Index").await;
    assert!(
        found.iter().any(|l| l
            .uri
            .as_str()
            .ends_with("/resources/js/Pages/Users/Index.vue")),
        "go-to-definition should open the page, got {found:?}"
    );
    let hover = hover_on(&backend, &uri, &caller, "Users/Index").await;
    assert!(
        hover.contains("resources/js/Pages/Users/Index.vue"),
        "hover should name the page file, got {hover}"
    );
}

#[tokio::test]
async fn inertia_pages_follow_config_inertia() {
    let (backend, _dir, uri, caller) = workspace(
        "return Inertia::render('Dashboard');",
        &[
            (
                "config/inertia.php",
                "<?php\nreturn ['pages' => ['paths' => [resource_path('js/Screens')], 'extensions' => ['svelte']]];\n",
            ),
            ("resources/js/Screens/Dashboard.svelte", ""),
            ("resources/js/Pages/Dashboard.vue", ""),
        ],
    )
    .await;

    assert!(
        diagnostics(&backend, &uri, &caller, "invalid_inertia_page").is_empty(),
        "the configured directory holds the page"
    );
    let found = definitions_at(&backend, &uri, &caller, "Dashboard").await;
    assert!(
        found.iter().any(|l| l
            .uri
            .as_str()
            .ends_with("/resources/js/Screens/Dashboard.svelte")),
        "go-to-definition should use the configured directory, got {found:?}"
    );
}

#[tokio::test]
async fn a_missing_inertia_page_can_be_created() {
    let (backend, dir, uri, caller) = workspace(
        "return Inertia::render('Users/Edit');",
        &[(
            "resources/js/Pages/Users/Index.vue",
            "<template></template>\n",
        )],
    )
    .await;

    let line = caller
        .lines()
        .position(|line| line.contains("Users/Edit"))
        .unwrap() as u32;
    let actions = get_code_actions_in_range(
        &backend,
        uri.as_str(),
        &caller,
        Range::new(Position::new(line, 0), Position::new(line, 200)),
    );
    let action =
        find_action(&actions, "Create missing Inertia page").expect("should offer the action");
    let edit = action.edit.as_ref().expect("action should carry an edit");
    let Some(ops) = edit.document_changes.as_ref() else {
        panic!("expected resource operations, got {edit:?}");
    };
    let DocumentChange::CreateFile(create) = &ops[0] else {
        panic!("expected a CreateFile operation, got {ops:?}");
    };
    assert_eq!(
        create.uri.to_file_path().unwrap(),
        dir.path().join("resources/js/Pages/Users/Edit.vue")
    );
    let text: String = doc_change_edits_for_uri(edit, &create.uri)
        .into_iter()
        .map(|edit| edit.new_text)
        .collect();
    assert!(text.contains("<template>"), "{text}");
}

#[tokio::test]
async fn a_page_name_that_leaves_the_page_directory_is_not_created() {
    let (backend, _dir, uri, caller) = workspace(
        "return Inertia::render('../../../../tmp/phpantom-escape');",
        &[(
            "resources/js/Pages/Users/Index.vue",
            "<template></template>\n",
        )],
    )
    .await;

    assert_eq!(
        diagnostics(&backend, &uri, &caller, "invalid_inertia_page").len(),
        1,
        "a name outside the page directories is not a page"
    );
    let line = caller
        .lines()
        .position(|line| line.contains("phpantom-escape"))
        .unwrap() as u32;
    let actions = get_code_actions_in_range(
        &backend,
        uri.as_str(),
        &caller,
        Range::new(Position::new(line, 0), Position::new(line, 200)),
    );
    assert!(
        find_action(&actions, "Create missing Inertia page").is_none(),
        "must not create a file outside the page directory, got {actions:?}"
    );
}

#[tokio::test]
async fn inertia_pages_complete() {
    let content = "<?php\nInertia\\Inertia::render('Us');\n";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("resources/js/Pages/Users/Index.vue", ""),
            ("resources/js/Pages/Users/Show.vue", ""),
            ("resources/js/Pages/Dashboard.vue", ""),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = Uri::from_file_path(dir.path().join("app/usage.php")).unwrap();

    let pages = complete_labels_at(&backend, &uri, content, 1, 27).await;
    assert_eq!(
        pages,
        vec!["Users/Index".to_string(), "Users/Show".to_string()]
    );
}

#[tokio::test]
async fn inertia_completes_only_the_rendered_pages_outer_prop_keys() {
    use crate::common::{complete_labels_at_opened, position_after};
    let source = r#"<?php
namespace App;
use Inertia\Inertia as Pages;
use Vendor\Inertia;
inertia(props: ['se' => 1], component: 'Home');
Pages::render('Orders', ['su' => 1]);
Pages::render('Profile', ['di' => 1]);
Pages::render('Users/Show', ['user' => null, '' => null]);
Pages::render(/* page */ 'Users/Show', ['us' => 1, 'ti' => 2]);
\inertia('Home', props: array('se' => 1));
Inertia::render('Users/Show', ['foreign' => 1]);
\Inertia::render('Users/Show', ['global' => 1]);
Pages::render('Users/Show', ['user' => ['nested' => 1]]);
Pages::render('Users/Show', ['user' => 'value']);
Pages::render('Users/Show' . $suffix, ['dynamic' => 1]);
Pages::render('Users/Show', [], ['third' => 1]);
\Inertia\Inertia::render('Users/Show', ['']);
"#;
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_APP_COMPOSER,
        &[
            ("app/usage.php", source),
            (
                "screens/Orders.svelte",
                "<script module>export const summaryIgnored = 1;</script><script>let { summary: label, ...rest } = $props();</script>",
            ),
            (
                "screens/Profile.jsx",
                "export default function Profile({ displayName: name }) { return <h1>{name}</h1> }",
            ),
            (
                "config/inertia.php",
                "<?php return ['pages' => ['paths' => ['screens']]];",
            ),
            (
                "screens/Users/Show.vue",
                "<script setup lang='ts'>defineProps<{user: { privateName: string }, title?: string}>()</script>",
            ),
            (
                "screens/Home.tsx",
                "export interface Props { section: string }; export default function Home({section}: Props) { return <p>{section}</p> }",
            ),
        ],
    );
    backend.initialized(InitializedParams {}).await;
    let uri = open_php_file(&backend, "app/usage.php").await;
    for (needle, expected) in [
        ("['us", vec!["user"]),
        (", 'ti", vec!["title"]),
        ("array('se", vec!["section"]),
        ("props: ['se", vec!["section"]),
        ("Orders', ['su", vec!["summary"]),
        ("Profile', ['di", vec!["displayName"]),
        ("null, '", vec!["title"]),
        ("Show', ['']", vec!["title", "user"]),
    ] {
        let mut at = position_after(source, needle);
        if needle.ends_with("']") {
            at.character -= 2;
        }
        assert_eq!(
            complete_labels_at_opened(&backend, &uri, at.line, at.character).await,
            expected,
            "{needle}"
        );
    }
    for needle in [
        "['foreign",
        "['global",
        "['nested",
        "=> 'value",
        "['dynamic",
        "['third",
    ] {
        let mut at = position_after(source, needle);
        at.character -= (needle.len() - needle.trim_end_matches(char::is_alphabetic).len()) as u32;
        let labels = complete_labels_at_opened(&backend, &uri, at.line, at.character).await;
        assert!(
            !labels.iter().any(|key| key == "user" || key == "title"),
            "{needle}: {labels:?}"
        );
    }
    std::fs::write(
        dir.path().join("screens/Users/Show.vue"),
        "<script setup>defineProps(['username'])</script>",
    )
    .unwrap();
    let at = position_after(source, "['us");
    assert_eq!(
        complete_labels_at_opened(&backend, &uri, at.line, at.character).await,
        ["username"]
    );
}

#[tokio::test]
async fn inertia_prop_edit_replaces_the_key_and_escapes_its_delimiter() {
    use crate::common::{complete_at_opened, position_after};
    let (backend, _dir, uri, source) = workspace(
        "return Inertia::render('Bakery', ['bakery' => 1]);",
        &[(
            "resources/js/Pages/Bakery.vue",
            r#"<script setup>defineProps(["baker's choice"])</script>"#,
        )],
    )
    .await;
    let at = position_after(&source, "['ba");
    let items = complete_at_opened(&backend, &uri, at.line, at.character).await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "baker's choice");
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
        panic!("expected a prop key edit");
    };
    assert_eq!(edit.new_text, r"baker\'s choice");
    assert_eq!(
        edit.range,
        Range::new(
            position_after(&source, "['"),
            position_after(&source, "['bakery")
        )
    );
}
