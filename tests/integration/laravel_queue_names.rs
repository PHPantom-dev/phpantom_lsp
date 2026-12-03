//! Free-form queue names in typed Laravel calls.
use crate::common::{
    complete_at_opened, create_psr4_workspace, definition_locations, goto_definition_at,
    hover_text, open_php, position_after,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const JOB: &str = r#"<?php
namespace App;
use Illuminate\Bus\Queueable;
class Report {
    use Queueable;
    public static function dispatch(): \Illuminate\Foundation\Bus\PendingDispatch {}
    public function select(): void {
        $this->onQueue(b'emails');
        $this->onQueue('billing\'s');
        $this->onConnection('redis');
    }
}
"#;

const DISPATCH: &str = r#"<?php
namespace App;
function send(Report $job, Other $other, \Illuminate\Mail\Mailer $mailer, string $name): void {
    Report::dispatch()->ONQUEUE(queue: 'emails');
    $job?->onQueue(B'em');
    $job->onQueue("billing\x21");
    $mailer->onQueue(view: 'template', queue: 'priority');
    $other->onQueue('emails');
    $other->onQueue('unrelated');
    $job->onQueue(wrong: 'wrong-slot');
    $job->onQueue($name);
}
class Other {
    public function onQueue(string $queue): void {}
}
"#;

async fn workspace() -> (Backend, tempfile::TempDir, Uri, Uri) {
    let (backend, dir) = create_psr4_workspace(
        r#"{"require":{"laravel/framework":"^13.0"},"autoload":{"psr-4":{"App\\":"app/","Illuminate\\":"framework/"}}}"#,
        &[
            (
                "framework/Bus/Queueable.php",
                r#"<?php namespace Illuminate\Bus; trait Queueable { public function onQueue($queue): static { return $this; } public function onConnection($connection): static { return $this; } }"#,
            ),
            (
                "framework/Foundation/Bus/PendingDispatch.php",
                r#"<?php namespace Illuminate\Foundation\Bus; class PendingDispatch { public function onQueue($queue): static { return $this; } }"#,
            ),
            (
                "framework/Mail/Mailer.php",
                r#"<?php namespace Illuminate\Mail; class Mailer { public function onQueue($queue, $view): void {} }"#,
            ),
            ("vendor/composer/installed.json", r#"{"packages":[]}"#),
            ("other/vendor/composer/installed.json", r#"{"packages":[]}"#),
            (
                "other/composer.json",
                r#"{"require":{"laravel/framework":"^13.0"},"autoload":{"psr-4":{"Other\\":"src/"}}}"#,
            ),
            (
                "other/src/Worker.php",
                r#"<?php namespace Other; function send(\Illuminate\Foundation\Bus\PendingDispatch $job) { $job->onQueue('foreign'); $job->onQueue('emails'); }"#,
            ),
            ("app/Report.php", JOB),
            ("app/Dispatch.php", DISPATCH),
        ],
    );
    let root = dunce::canonicalize(dir.path()).unwrap();
    *backend.workspace_root().write() = Some(root.clone());
    backend.initialized(InitializedParams {}).await;
    let job = Uri::from_file_path(root.join("app/Report.php")).unwrap();
    let dispatch = Uri::from_file_path(root.join("app/Dispatch.php")).unwrap();
    crate::common::open_php_file(&backend, "other/src/Worker.php").await;
    open_php(&backend, &dispatch, DISPATCH).await;
    backend.ensure_workspace_indexed();
    (backend, dir, job, dispatch)
}

async fn items_at(backend: &Backend, uri: &Uri, source: &str, needle: &str) -> Vec<CompletionItem> {
    let pos = position_after(source, needle);
    complete_at_opened(backend, uri, pos.line, pos.character).await
}

#[tokio::test]
async fn laravel_queue_names_complete_other_confirmed_sites_and_replace_the_literal() {
    let (backend, _dir, job, dispatch) = workspace().await;
    let start = "$job?->onQueue(B'";
    let items = items_at(&backend, &dispatch, DISPATCH, start).await;
    assert_eq!(
        items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        ["billing!", "billing's", "emails", "priority"]
    );
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[1].text_edit else {
        panic!("missing queue edit")
    };
    assert_eq!(edit.new_text, "billing\\'s");
    assert_eq!(
        edit.range,
        Range::new(
            position_after(DISPATCH, start),
            position_after(DISPATCH, "$job?->onQueue(B'em")
        )
    );
    let items = items_at(&backend, &dispatch, DISPATCH, "$job?->onQueue(B'em").await;
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].label, "emails");
    let items = items_at(&backend, &dispatch, DISPATCH, "$job->onQueue(\"bill").await;
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &items[0].text_edit else {
        panic!("missing queue edit")
    };
    assert_eq!(edit.new_text, "billing's");
    assert_eq!(
        edit.range.end,
        position_after(DISPATCH, "$job->onQueue(\"billing\\x21")
    );
    let dispatch_items = items_at(&backend, &dispatch, DISPATCH, "ONQUEUE(queue: 'em").await;
    assert_eq!(
        dispatch_items
            .iter()
            .filter(|i| i.label == "emails")
            .count(),
        1
    );
    let mailer_items = items_at(&backend, &dispatch, DISPATCH, "queue: 'pri").await;
    assert!(mailer_items.is_empty());
    for needle in [
        "$other->onQueue('",
        "$job->onQueue(wrong: '",
        "$mailer->onQueue(view: '",
    ] {
        assert!(
            !items_at(&backend, &dispatch, DISPATCH, needle)
                .await
                .iter()
                .any(|i| i.label == "emails")
        );
    }

    // An unsaved change to the only use removes the old name immediately.
    let changed = JOB.replace("billing\\'s", "overnight");
    open_php(&backend, &job, &changed).await;
    let items = items_at(&backend, &dispatch, DISPATCH, start).await;
    assert_eq!(
        items
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        ["billing!", "emails", "overnight", "priority"]
    );
}

#[tokio::test]
async fn laravel_queue_names_navigate_between_uses_and_accept_first_use() {
    let (backend, _dir, job, dispatch) = workspace().await;
    let job_start = position_after(JOB, "$this->onQueue(b'");
    let dispatch_start = position_after(DISPATCH, "ONQUEUE(queue: '");
    for (uri, source, needle, target_uri, target_start) in [
        (&dispatch, DISPATCH, "ONQUEUE(queue: 'ema", &job, job_start),
        (&job, JOB, "$this->onQueue(b'ema", &dispatch, dispatch_start),
    ] {
        let pos = position_after(source, needle);
        let locations =
            definition_locations(goto_definition_at(&backend, uri, pos.line, pos.character).await);
        assert_eq!(locations.len(), 1, "{locations:?}");
        assert_eq!(
            (&locations[0].uri, locations[0].range.start),
            (target_uri, target_start)
        );
        for include in [false, true] {
            let refs = backend
                .find_references(uri.as_str(), source, pos, include)
                .unwrap();
            assert_eq!(refs.len(), 2, "{refs:?}");
            for (uri, start) in [(&job, job_start), (&dispatch, dispatch_start)] {
                assert!(refs.iter().any(|r| &r.uri == uri
                    && r.range.start == start
                    && r.range.end.character == start.character + 6));
            }
        }
    }
    let pos = position_after(DISPATCH, "queue: 'pri");
    assert!(
        hover_text(
            &backend
                .handle_hover(dispatch.as_str(), DISPATCH, pos)
                .unwrap()
        )
        .contains("Queue")
    );
    assert!(
        definition_locations(
            goto_definition_at(&backend, &dispatch, pos.line, pos.character).await
        )
        .is_empty()
    );
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(dispatch.as_str(), DISPATCH, &mut diags);
    assert!(
        diags.iter().all(|d| d.range.start.line != pos.line),
        "{diags:?}"
    );
}

#[tokio::test]
async fn laravel_queue_name_completion_in_an_unclosed_literal_stays_on_its_line() {
    let (backend, _dir, _job, dispatch) = workspace().await;
    let source = DISPATCH.replace(
        "    $job->onQueue($name);\n",
        "    $job->onQueue('em\n    $other->onQueue('later');\n",
    );
    open_php(&backend, &dispatch, &source).await;
    let needle = "$job->onQueue('em";
    let items = items_at(&backend, &dispatch, &source, needle).await;
    let item = items
        .iter()
        .find(|i| i.label == "emails")
        .expect("emails offered");
    let Some(CompletionItemTextEdit::TextEdit(edit)) = &item.text_edit else {
        panic!("missing queue edit")
    };
    assert_eq!(edit.range.end, position_after(&source, needle), "{edit:?}");
}
