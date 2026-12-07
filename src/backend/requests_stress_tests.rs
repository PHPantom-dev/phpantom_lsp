//! Position requests driven against a server whose parses run in the
//! background, interleaved with everything else that publishes a parse of
//! the same file: edits, saves, closing and reopening, and the watcher
//! reindexing it from disk.
//!
//! Each request has to answer for the text it was asked about, and none may
//! stall waiting for a parse.

use std::future::Future;
use std::time::Duration;

use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

use crate::Backend;

/// How long a batch of requests may take before it counts as stalled.  A
/// healthy batch takes milliseconds; this only has to tell that apart
/// from a request that never returns.
const WATCHDOG: Duration = Duration::from_secs(60);

const REVISIONS: usize = 48;

/// Revision `k` of the file.  The two classes swap places on every
/// revision, so each even revision and the odd one after it have the same
/// length, and every other pair moves both classes down a line.
fn source(k: usize) -> String {
    let padding = "\n".repeat((k / 2) % 4);
    let (first, second) = if k.is_multiple_of(2) {
        ("Widget", "Gadget")
    } else {
        ("Gadget", "Widget")
    };
    format!(
        "<?php\n{padding}class {first} {{}}\nclass {second} {{}}\n\
         function useWidget(Widget $widget, Gadget $gadget): void {{ $widget; $gadget; }}\n"
    )
}

/// The position of the first `needle` on the line that starts with
/// `line_start`, plus `skip` characters.
fn find(text: &str, line_start: &str, needle: &str, skip: u32) -> Position {
    let (line, content) = text
        .lines()
        .enumerate()
        .find(|(_, line)| line.starts_with(line_start))
        .unwrap();
    Position::new(line as u32, content.find(needle).unwrap() as u32 + skip)
}

/// The text `range` covers in `text`, which is single-line ASCII here.
fn covered(text: &str, range: Range) -> &str {
    assert_eq!(range.start.line, range.end.line, "{range:?}");
    let line = text.lines().nth(range.start.line as usize).unwrap();
    &line[range.start.character as usize..range.end.character as usize]
}

fn document(uri: &Uri) -> TextDocumentIdentifier {
    TextDocumentIdentifier { uri: uri.clone() }
}

fn at(uri: &Uri, position: Position) -> TextDocumentPositionParams {
    TextDocumentPositionParams {
        text_document: document(uri),
        position,
    }
}

async fn guarded<T>(what: &str, future: impl Future<Output = T>) -> T {
    tokio::time::timeout(WATCHDOG, future)
        .await
        .unwrap_or_else(|_| panic!("{what} stalled"))
}

/// The requests asked about revision `k`, all in flight at once, checked
/// against that revision's text.
async fn check_revision(backend: &Backend, uri: &Uri, k: usize) {
    let text = source(k);
    let signature = "function useWidget";
    let widget_class = find(&text, signature, "Widget $", 0);
    let widget_variable = find(&text, signature, "$widget", 2);
    let gadget_class = find(&text, signature, "Gadget $", 1);
    let declaration = |name: &str| {
        let line = format!("class {name}");
        find(&text, &line, &line, 0)
    };

    let definition = |position| {
        backend.goto_definition(DefinitionParams {
            text_document_position_params: at(uri, position),
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
        })
    };
    let definitions = async {
        for (position, name) in [(widget_class, "Widget"), (gadget_class, "Gadget")] {
            let answer = definition(position).await;
            let Ok(Some(DefinitionResponse::Definition(Definition::Location(location)))) = answer
            else {
                panic!("revision {k}: definition of {name} answered {answer:?}");
            };
            assert_eq!(
                location.range.start,
                declaration(name),
                "revision {k}: definition of {name}"
            );
        }
    };

    let references = async {
        let answer = backend
            .references(ReferenceParams {
                text_document_position_params: at(uri, widget_variable),
                context: ReferenceContext {
                    include_declaration: true,
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await
            .unwrap_or_else(|error| panic!("revision {k}: references failed: {error:?}"))
            .unwrap_or_default();
        assert_eq!(answer.len(), 2, "revision {k}: references {answer:?}");
        for location in answer {
            assert_eq!(covered(&text, location.range), "$widget", "revision {k}");
        }
    };

    let rename = async {
        let edits = backend
            .rename(RenameParams {
                text_document_position_params: at(uri, widget_variable),
                new_name: "$thing".to_string(),
                work_done_progress_params: Default::default(),
            })
            .await
            .unwrap_or_else(|error| panic!("revision {k}: rename failed: {error:?}"))
            .and_then(|edit| edit.changes)
            .and_then(|mut changes| changes.remove(uri))
            .unwrap_or_default();
        assert_eq!(edits.len(), 2, "revision {k}: rename {edits:?}");
        for edit in edits {
            assert!(
                matches!(covered(&text, edit.range), "$widget" | "widget"),
                "revision {k}: rename edits {:?}",
                covered(&text, edit.range)
            );
        }
    };

    let prepare_rename = async {
        let answer = backend.prepare_rename(at(uri, widget_variable)).await;
        let range = match answer {
            Ok(Some(PrepareRenameResult::Range(range))) => range,
            Ok(Some(PrepareRenameResult::PrepareRenamePlaceholder(p))) => p.range,
            other => panic!("revision {k}: prepare rename answered {other:?}"),
        };
        assert!(
            matches!(covered(&text, range), "$widget" | "widget"),
            "revision {k}: prepare rename covers {:?}",
            covered(&text, range)
        );
    };

    let hover = async {
        let answer = backend
            .hover(HoverParams {
                text_document_position_params: at(uri, widget_class),
                work_done_progress_params: Default::default(),
            })
            .await;
        let Ok(Some(hover)) = answer else {
            panic!("revision {k}: hover answered {answer:?}");
        };
        let Contents::MarkupContent(markup) = &hover.contents else {
            panic!("revision {k}: hover answered {hover:?}");
        };
        assert!(
            markup.value.contains("class Widget"),
            "revision {k}: hover {}",
            markup.value
        );
        if let Some(range) = hover.range {
            assert_eq!(covered(&text, range), "Widget", "revision {k}");
        }
    };

    // A range feature may decline while the parse is pending, but what it
    // does answer must describe this revision.
    let highlight = async {
        let answer = backend
            .document_highlight(DocumentHighlightParams {
                text_document_position_params: at(uri, widget_variable),
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            })
            .await;
        match answer {
            Ok(Some(highlights)) => {
                assert_eq!(highlights.len(), 2, "revision {k}: {highlights:?}");
                for highlight in highlights {
                    assert_eq!(covered(&text, highlight.range), "$widget", "revision {k}");
                }
            }
            Err(error) => assert_eq!(
                error.code,
                tower_lsp_server::jsonrpc::ErrorCode::ContentModified,
                "revision {k}"
            ),
            Ok(None) => panic!("revision {k}: no highlights"),
        }
    };

    guarded(&format!("revision {k}'s requests"), async {
        tokio::join!(
            definitions,
            references,
            rename,
            prepare_rename,
            hover,
            highlight
        );
    })
    .await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn position_requests_answer_for_the_text_they_were_asked_about() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("Widgets.php");
    std::fs::write(&path, source(0)).unwrap();
    let path = dunce::canonicalize(&path).unwrap();
    let mut backend =
        Backend::new_test_with_workspace(dunce::canonicalize(dir.path()).unwrap(), vec![]);
    // Parse edits on a background task, as the server does.
    backend.state_mut().sync_ast_updates = false;
    backend.ensure_workspace_indexed();
    let uri: Uri = crate::util::path_to_uri(&path).parse().unwrap();

    let open = |k: usize| {
        backend.did_open(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: "php".to_string().into(),
                version: k as i32,
                text: source(k),
            },
        })
    };
    guarded("opening the file", open(0)).await;

    for k in 1..REVISIONS {
        guarded(
            &format!("editing to revision {k}"),
            backend.did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    text_document_identifier: document(&uri),
                    version: k as i32,
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument { text: source(k) },
                    ),
                ],
            }),
        )
        .await;

        if k % 5 == 2 {
            guarded(
                "saving",
                backend.did_save(DidSaveTextDocumentParams {
                    text_document: document(&uri),
                    text: None,
                }),
            )
            .await;
        }
        if k % 7 == 3 {
            guarded(
                "closing",
                backend.did_close(DidCloseTextDocumentParams {
                    text_document: document(&uri),
                }),
            )
            .await;
            guarded("reopening", open(k)).await;
        }

        // The watcher reports the file written to disk with other text,
        // while the requests are in flight.
        let reindex = async {
            if k % 3 == 1 {
                std::fs::write(&path, source(k + 1)).unwrap();
                backend
                    .did_change_watched_files(DidChangeWatchedFilesParams {
                        changes: vec![FileEvent {
                            uri: uri.clone(),
                            kind: FileChangeType::Changed,
                        }],
                    })
                    .await;
            }
        };
        guarded(&format!("revision {k}"), async {
            tokio::join!(check_revision(&backend, &uri, k), reindex)
        })
        .await;
    }
}
