//! Workspace diagnostics as an editor sees them: the background pass over
//! the files that are not open, and the `workspace/diagnostic` pulls that
//! deliver what it found.

use std::time::Duration;

use serde_json::{Value, json};
use tower_lsp_server::gen_lsp_types::Uri;

use crate::common::lsp_transport::{TransportClient, serve_backend};
use crate::common::{relative_path, uri_for, write_file_at};

/// Read messages until `pred` accepts one, answering the progress tokens
/// the server asks for on the way.
async fn read_answering(
    client: &mut TransportClient,
    what: &str,
    pred: impl Fn(&Value) -> bool,
) -> Value {
    loop {
        let message = tokio::time::timeout(
            Duration::from_secs(60),
            client.read_until(what, |message| {
                pred(message) || message["method"] == "window/workDoneProgress/create"
            }),
        )
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for {what}"));
        if pred(&message) {
            return message;
        }
        client
            .send(
                "the create response",
                json!({ "jsonrpc": "2.0", "id": message["id"], "result": null }),
            )
            .await;
    }
}

/// Send a workspace pull as request `id`, naming the reports in `previous`
/// as the ones the client already has.
async fn send_pull(client: &mut TransportClient, id: i64, previous: Value) {
    client
        .send(
            "a workspace pull",
            json!({
                "jsonrpc": "2.0", "id": id, "method": "workspace/diagnostic",
                "params": { "previousResultIds": previous }
            }),
        )
        .await;
}

/// [`send_pull`], and the reports it is answered with.
async fn pull(client: &mut TransportClient, id: i64, previous: Value) -> Vec<Value> {
    send_pull(client, id, previous).await;
    let response = read_answering(client, "the pull's response", |message| {
        message.get("method").is_none() && message["id"] == id
    })
    .await;
    response["result"]["items"]
        .as_array()
        .unwrap_or_else(|| panic!("no items in {response}"))
        .clone()
}

/// The report among `items` on the file `name` of the workspace.
fn report_on<'a>(items: &'a [Value], dir: &tempfile::TempDir, name: &str) -> Option<&'a Value> {
    items.iter().find(|item| {
        let uri: Uri = item["uri"].as_str().unwrap().parse().unwrap();
        relative_path(dir, &uri) == name
    })
}

/// The codes of the diagnostics in the full report `report`.
fn codes(report: &Value) -> Vec<&str> {
    report["items"]
        .as_array()
        .unwrap_or_else(|| panic!("not a full report: {report}"))
        .iter()
        .filter_map(|diagnostic| diagnostic["code"].as_str())
        .collect()
}

/// The pass diagnoses the files that are not open, reports nothing for a
/// clean one, and leaves an open one to its live diagnostics.  A pull that
/// names the report it already has is told it is unchanged.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_pass_diagnoses_unopened_files_and_pulls_deliver_the_results() {
    let dir = tempfile::tempdir().unwrap();
    let broken = |class: &str| {
        format!(
            "<?php\nnamespace App;\nclass {class} {{ public function f(): void {{ $x = new MissingClass(); }} }}\n"
        )
    };
    write_file_at(
        dir.path(),
        ".phpantom.toml",
        "[diagnostics]\nworkspace = true\nworkspace-external = false\n",
    );
    write_file_at(dir.path(), "src/Broken.php", &broken("Broken"));
    write_file_at(
        dir.path(),
        "src/Clean.php",
        "<?php\nnamespace App;\nclass Clean { public function f(): void {} }\n",
    );
    // As broken on disk as the first one, but fixed in the editor.
    write_file_at(dir.path(), "src/Open.php", &broken("Open"));

    let mut client = serve_backend();
    client
        .initialize_with(json!({
            "rootUri": Uri::from_file_path(dir.path()).unwrap().as_str(),
            "capabilities": {
                "textDocument": { "diagnostic": {} },
                "window": { "workDoneProgress": true }
            }
        }))
        .await;
    client
        .send(
            "didOpen",
            json!({
                "jsonrpc": "2.0", "method": "textDocument/didOpen",
                "params": { "textDocument": {
                    "uri": uri_for(&dir, "src/Open.php").as_str(),
                    "languageId": "php",
                    "version": 1,
                    "text": "<?php\nnamespace App;\nclass Open {}\n"
                }}
            }),
        )
        .await;

    // The pass waits for the first pull, and is over when its progress is.
    // The pull's own response may come after the progress begins, so it is
    // not waited for.
    send_pull(&mut client, 2, json!([])).await;
    let begin = read_answering(&mut client, "the pass to begin", |message| {
        message["method"] == "$/progress"
            && message["params"]["value"]["title"] == "PHPantom: Workspace diagnostics"
    })
    .await;
    let token = begin["params"]["token"].clone();
    read_answering(&mut client, "the pass to end", |message| {
        message["method"] == "$/progress"
            && message["params"]["token"] == token
            && message["params"]["value"]["kind"] == "end"
    })
    .await;

    let items = pull(&mut client, 3, json!([])).await;
    let report = report_on(&items, &dir, "src/Broken.php").expect("Broken.php is reported");
    assert_eq!(report["kind"], "full");
    assert!(codes(report).contains(&"unknown_class"), "{report}");
    assert!(
        report_on(&items, &dir, "src/Clean.php").is_none(),
        "a file with no problems is not reported: {items:?}"
    );
    if let Some(open) = report_on(&items, &dir, "src/Open.php") {
        assert!(
            !codes(open).contains(&"unknown_class"),
            "an open file is judged by its text in the editor: {open}"
        );
    }

    let result_id = report["resultId"].as_str().expect("a result id");
    let previous = json!([{ "uri": report["uri"], "value": result_id }]);
    let items = pull(&mut client, 4, previous).await;
    let report = report_on(&items, &dir, "src/Broken.php").expect("Broken.php is reported");
    assert_eq!(report["kind"], "unchanged", "{report}");
    assert_eq!(report["resultId"], result_id);
}

/// Saving a file sends the new problems of the files it breaks, although
/// they are not open, and an empty set once a second save fixes them.  Each
/// save follows its edit at once, as format-on-save does.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn saving_a_file_updates_the_closed_files_that_use_it() {
    let shape = |method: &str| {
        format!("<?php\nnamespace App;\ninterface Shape {{ public function {method}(): int; }}\n")
    };
    let dir = tempfile::tempdir().unwrap();
    write_file_at(
        dir.path(),
        ".phpantom.toml",
        "[diagnostics]\nworkspace = true\nworkspace-external = false\n",
    );
    write_file_at(dir.path(), "src/Shape.php", &shape("area"));
    write_file_at(
        dir.path(),
        "src/Caller.php",
        "<?php\nnamespace App;\nclass Caller { public function run(Shape $s): int { return $s->area(); } }\n",
    );

    let mut client = serve_backend();
    client
        .initialize_with(json!({
            "rootUri": Uri::from_file_path(dir.path()).unwrap().as_str(),
            "capabilities": { "window": { "workDoneProgress": true } }
        }))
        .await;
    let begin = read_answering(&mut client, "the pass to begin", |message| {
        message["method"] == "$/progress"
            && message["params"]["value"]["title"] == "PHPantom: Workspace diagnostics"
    })
    .await;
    let token = begin["params"]["token"].clone();
    read_answering(&mut client, "the pass to end", |message| {
        message["method"] == "$/progress"
            && message["params"]["token"] == token
            && message["params"]["value"]["kind"] == "end"
    })
    .await;

    let shape_uri = uri_for(&dir, "src/Shape.php").to_string();
    client
        .send(
            "didOpen",
            json!({
                "jsonrpc": "2.0", "method": "textDocument/didOpen",
                "params": { "textDocument": {
                    "uri": shape_uri, "languageId": "php", "version": 1, "text": shape("area")
                }}
            }),
        )
        .await;
    for (version, method, expected) in [(2, "size", vec!["unknown_member"]), (3, "area", vec![])] {
        client
            .send(
                "didChange",
                json!({
                    "jsonrpc": "2.0", "method": "textDocument/didChange",
                    "params": {
                        "textDocument": { "uri": shape_uri, "version": version },
                        "contentChanges": [{ "text": shape(method) }]
                    }
                }),
            )
            .await;
        client
            .send(
                "didSave",
                json!({
                    "jsonrpc": "2.0", "method": "textDocument/didSave",
                    "params": { "textDocument": { "uri": shape_uri } }
                }),
            )
            .await;
        let published = read_answering(&mut client, "the caller's diagnostics", |message| {
            message["method"] == "textDocument/publishDiagnostics"
                && message["params"]["uri"]
                    .as_str()
                    .is_some_and(|uri| uri.ends_with("/src/Caller.php"))
        })
        .await;
        let codes: Vec<&str> = published["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|diagnostic| diagnostic["code"].as_str())
            .collect();
        assert_eq!(codes, expected, "after renaming to {method}: {published}");
    }
}
