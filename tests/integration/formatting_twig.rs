//! Formatting a Twig template through the server. What a formatted one
//! looks like is covered next to the formatter.

use crate::common::{
    absolute_uri, apply_edits, create_test_backend, initialize_with_options, open_document,
    uri_for, write_file_at,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const UNFORMATTED: &str =
    "{%if post%}\n<h1>{{post.title}}</h1>\n<p>{{post.text|raw}}</p>\n{%endif%}\n";

fn spaces(tab_size: u32) -> FormattingOptions {
    FormattingOptions {
        tab_size,
        insert_spaces: true,
        ..FormattingOptions::default()
    }
}

async fn format(
    backend: &Backend,
    uri: &Uri,
    text: &str,
    options: FormattingOptions,
) -> Option<String> {
    open_document(backend, uri, "twig", text).await;
    let edits = backend
        .formatting(DocumentFormattingParams {
            text_document: TextDocumentIdentifier { uri: uri.clone() },
            options,
            work_done_progress_params: WorkDoneProgressParams::default(),
        })
        .await
        .unwrap()?;
    Some(apply_edits(text, &edits))
}

#[tokio::test]
async fn a_template_is_formatted_with_the_editors_indentation() {
    let backend = create_test_backend();
    let uri = absolute_uri("templates/page.html.twig");

    let formatted = format(&backend, &uri, UNFORMATTED, spaces(2))
        .await
        .unwrap();
    assert_eq!(
        formatted,
        "{% if post %}\n  <h1>{{ post.title }}</h1>\n  <p>{{ post.text|raw }}</p>\n{% endif %}\n"
    );
    assert_eq!(format(&backend, &uri, &formatted, spaces(2)).await, None);

    let tabs = FormattingOptions {
        insert_spaces: false,
        ..spaces(4)
    };
    assert_eq!(
        format(&backend, &uri, UNFORMATTED, tabs).await.unwrap(),
        "{% if post %}\n\t<h1>{{ post.title }}</h1>\n\t<p>{{ post.text|raw }}</p>\n{% endif %}\n"
    );
}

#[tokio::test]
async fn a_selection_is_formatted_without_the_lines_around_it() {
    let backend = create_test_backend();
    let uri = absolute_uri("templates/page.html.twig");
    open_document(&backend, &uri, "twig", UNFORMATTED).await;

    let edits = backend
        .range_formatting(DocumentRangeFormattingParams {
            text_document: TextDocumentIdentifier { uri },
            range: Range::new(Position::new(2, 0), Position::new(3, 0)),
            options: spaces(4),
            work_done_progress_params: WorkDoneProgressParams::default(),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        apply_edits(UNFORMATTED, &edits),
        "{%if post%}\n<h1>{{post.title}}</h1>\n    <p>{{ post.text|raw }}</p>\n{%endif%}\n"
    );
}

#[tokio::test]
async fn formatting_switched_off_leaves_templates_alone() {
    let dir = tempfile::tempdir().unwrap();
    write_file_at(dir.path(), "composer.json", "{}");
    write_file_at(
        dir.path(),
        ".phpantom.toml",
        "[formatting]\nenabled = false\n",
    );
    let backend = Backend::new_test();
    initialize_with_options(&backend, dir.path(), None).await;

    let uri = uri_for(&dir, "templates/page.html.twig");
    assert_eq!(format(&backend, &uri, UNFORMATTED, spaces(4)).await, None);
}
