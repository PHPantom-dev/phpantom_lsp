//! Tests for Artisan command-name and signature support.
//!
//! A command declared by a `$signature` (or `$name` / `#[AsCommand]`) is
//! surfaced when referenced as a string literal: it completes inside
//! `Artisan::call('|')`, resolves to its declaring class, and unknown names
//! are flagged.  Own arguments/options complete against the enclosing
//! command's signature.

use crate::common::message_text;
use crate::common::{
    LARAVEL_SRC_COMPOSER, complete_labels_at_opened, create_initialized_psr4_workspace,
    create_psr4_workspace, goto_definition_at, hover_response, messages_with_code, open_php_str,
    position_after, workspace_path, workspace_uri, write_file,
};
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const SYNC_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class SyncCommand extends Command
{
    protected $signature = 'app:sync {user} {--queue}';
    protected $description = 'Sync the things';
    public function handle(): void {}
}
";

const REPORT_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class ReportCommand extends Command
{
    protected $signature = 'reports:build {--format=}';
    public function handle(): void {}
}
";

/// Labels offered at `position` of the already-open `uri`.
async fn complete_at(
    backend: &phpantom_lsp::Backend,
    uri: &str,
    position: Position,
) -> Vec<String> {
    complete_labels_at_opened(
        backend,
        &Uri::parse(uri).unwrap(),
        position.line,
        position.character,
    )
    .await
}

#[tokio::test]
async fn command_name_completes_in_artisan_call() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Console/Commands/ReportCommand.php", REPORT_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(consumer, "Artisan::call('");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(
        labels.contains(&"app:sync".to_string()),
        "expected app:sync in {labels:?}"
    );
    assert!(
        labels.contains(&"reports:build".to_string()),
        "expected reports:build in {labels:?}"
    );
}

#[tokio::test]
async fn command_name_resolves_to_declaring_class() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    // Cursor on `app:sync` inside the string.
    let position = position_after(consumer, "Artisan::call('app");
    let result = goto_definition_at(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;

    let target = match result.expect("app:sync should resolve") {
        DefinitionResponse::Definition(Definition::Location(loc)) => loc.uri,
        DefinitionResponse::Definition(Definition::LocationList(locs)) => {
            locs.into_iter().next().unwrap().uri
        }
        DefinitionResponse::DefinitionLinkList(links) => {
            links.into_iter().next().unwrap().target_uri
        }
    };
    assert!(
        target
            .as_str()
            .ends_with("/Console/Commands/SyncCommand.php"),
        "should jump to SyncCommand.php, got {target}"
    );
}

#[tokio::test]
async fn unknown_command_name_is_flagged() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync');
        Artisan::call('does:not-exist');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert_eq!(
        command_diags.len(),
        1,
        "exactly one unknown command should be flagged, got {command_diags:?}"
    );
    assert!(
        message_text(&command_diags[0].message).contains("does:not-exist"),
        "message should name the bad command, got {:?}",
        command_diags[0].message
    );
}

/// A command runs another through `call()`, `callSilent()` or its alias
/// `callSilently()`, and an unknown name is flagged in each.
#[tokio::test]
async fn unknown_command_called_from_a_command_is_flagged() {
    let caller = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class CallerCommand extends Command
{
    protected $signature = 'app:caller';
    public function handle(): void {
        $this->call('app:sync');
        $this->call('nope:one');
        $this->callSilent('nope:two');
        $this->callSilently('nope:three');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Console/Commands/CallerCommand.php", caller),
        ],
        "src/Console/Commands/CallerCommand.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, caller, &mut diags);
    let mut flagged: Vec<String> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .map(|d| message_text(&d.message).to_string())
        .collect();
    flagged.sort();
    assert_eq!(flagged.len(), 3, "{flagged:?}");
    for (message, name) in flagged.iter().zip(["nope:one", "nope:three", "nope:two"]) {
        assert!(message.contains(name), "{message} should name {name}");
    }
}

#[tokio::test]
async fn signature_attribute_command_is_known() {
    let attribute_command = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Attributes\\Signature;
use Illuminate\\Console\\Command;
#[Signature('app:search:sync {--limit=50000 : Maximum queue rows to process per run}')]
class SearchSyncCommand extends Command
{
    public function handle(): void {}
}
";
    // The reference carries inline arguments; only the leading token is the
    // command name and nothing should be flagged.
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:search:sync --limit=50000');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            (
                "src/Console/Commands/SearchSyncCommand.php",
                attribute_command,
            ),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert!(
        command_diags.is_empty(),
        "attribute-declared command should be known, got {command_diags:?}"
    );
}

#[tokio::test]
async fn inline_arguments_do_not_hide_a_bad_name() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('does:not-exist --limit=5');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert_eq!(
        command_diags.len(),
        1,
        "the bad name should still be flagged, got {command_diags:?}"
    );
    assert!(
        message_text(&command_diags[0].message).contains("'does:not-exist'"),
        "message should name only the command, got {:?}",
        command_diags[0].message
    );
}

#[tokio::test]
async fn own_option_completes_against_signature() {
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[("src/Console/Commands/SyncCommand.php", SYNC_COMMAND)],
    );
    backend.initialized(InitializedParams {}).await;

    // Edit the command to reference its own option inside handle().
    let edited = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class SyncCommand extends Command
{
    protected $signature = 'app:sync {user} {--queue} {--conn=}';
    public function handle(): void {
        $this->option('');
    }
}
";
    let uri = Uri::from_file_path(dir.path().join("src/Console/Commands/SyncCommand.php"))
        .unwrap()
        .to_string();
    open_php_str(&backend, &uri, edited).await;

    let position = position_after(edited, "$this->option('");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(labels.contains(&"queue".to_string()), "got {labels:?}");
    assert!(labels.contains(&"conn".to_string()), "got {labels:?}");
    assert!(
        !labels.contains(&"user".to_string()),
        "arguments should not appear for option(), got {labels:?}"
    );
}

/// An apostrophe in a comment on the key's own line used to pair up with the
/// real opening quote, leaving the cursor looking like it was outside the
/// string and dropping the completion.
#[tokio::test]
async fn call_parameter_key_completes_past_an_apostrophe_in_a_comment() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync', [ /* don't ( */ '']);
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(consumer, "/* don't ( */ '");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(labels.contains(&"user".to_string()), "got {labels:?}");
    assert!(labels.contains(&"--queue".to_string()), "got {labels:?}");
}

/// The command is found by the name of its parameter, wherever it is written.
#[tokio::test]
async fn a_command_passed_by_name_offers_its_parameters() {
    let consumer = "\
<?php
namespace App;
class Runner {
    public function go(): void {
        $this->call(arguments: [''], command: 'app:sync --force');
    }
    public function call($command, array $arguments = []) {}
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(consumer, "arguments: ['");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(labels.contains(&"user".to_string()), "got {labels:?}");
    assert!(labels.contains(&"--queue".to_string()), "got {labels:?}");
}

/// The parameter array may be broken over lines, so the key's opening quote is
/// not always on the same line as the call.
#[tokio::test]
async fn call_parameter_key_completes_on_a_later_line() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync', [
            '' => 1,
        ]);
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(consumer, "[\n            '");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(labels.contains(&"user".to_string()), "got {labels:?}");
}

#[tokio::test]
async fn unknown_own_argument_is_flagged() {
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[("src/Console/Commands/SyncCommand.php", SYNC_COMMAND)],
    );
    backend.initialized(InitializedParams {}).await;

    let edited = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class SyncCommand extends Command
{
    protected $signature = 'app:sync {user}';
    public function handle(): void {
        $this->argument('user');
        $this->argument('nope');
    }
}
";
    let uri = Uri::from_file_path(dir.path().join("src/Console/Commands/SyncCommand.php"))
        .unwrap()
        .to_string();
    open_php_str(&backend, &uri, edited).await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, edited, &mut diags);

    let param_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command_parameter"))
        .collect();
    assert_eq!(
        param_diags.len(),
        1,
        "only the unknown argument should be flagged, got {param_diags:?}"
    );
    assert!(
        message_text(&param_diags[0].message).contains("nope"),
        "got {:?}",
        param_diags[0].message
    );
}

/// A package that names its command classes after the action alone and groups
/// them under `Commands/` rather than `Console/Commands/`, the way
/// `monicahq/laravel-cloudflare` ships `src/Commands/Reload.php`.
#[tokio::test]
async fn command_class_without_command_suffix_is_known() {
    let reload = "\
<?php
namespace App\\Commands;
use Illuminate\\Console\\Command;
final class Reload extends Command
{
    protected $signature = 'cloudflare:reload';
    protected $description = 'Reload trust proxies IPs and store in cache.';
    public function handle(): void {}
}
";
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('cloudflare:reload');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            // A conventionally-named command so the index is non-empty:
            // command diagnostics are skipped wholesale when nothing was
            // discovered.
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Commands/Reload.php", reload),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert!(
        command_diags.is_empty(),
        "cloudflare:reload is declared, so it should not be flagged, got {command_diags:?}"
    );
}

/// A command whose base class is one of the project's own is known by what
/// that class extends, whatever it is named.  A class with a `$signature`
/// that extends anything else is no command.
#[tokio::test]
async fn command_extending_it_through_a_project_base_class_is_known() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('tasks:prune');
        Artisan::call('letters:sign');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            (
                "src/Tasks/Task.php",
                "<?php\nnamespace App\\Tasks;\nuse Illuminate\\Console\\Command;\nabstract class Task extends Command {}\n",
            ),
            (
                "src/Tasks/NightlyTask.php",
                "<?php\nnamespace App\\Tasks;\nabstract class NightlyTask extends Task {}\n",
            ),
            (
                "src/Actions/Prune.php",
                "<?php\nnamespace App\\Actions;\nuse App\\Tasks\\NightlyTask as Base;\nclass Prune extends Base\n{\n    protected $signature = 'tasks:prune';\n}\n",
            ),
            (
                "src/Letters/Paper.php",
                "<?php\nnamespace App\\Letters;\nclass Paper {}\n",
            ),
            (
                "src/Letters/Letter.php",
                "<?php\nnamespace App\\Letters;\nclass Letter extends Paper\n{\n    protected $signature = 'letters:sign';\n}\n",
            ),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), consumer, &mut diags);
    assert_eq!(
        messages_with_code(&diags, "invalid_laravel_command"),
        ["Unknown command 'letters:sign'"]
    );
}

const PRUNE_CONSUMER: &str = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('tasks:prune');
    }
}
";

const PRUNE: &str = "<?php\nnamespace App\\Actions;\nuse App\\Tasks\\NightlyTask;\nclass Prune extends NightlyTask\n{\n    protected $signature = 'tasks:prune';\n}\n";
const PLAIN_TASK: &str = "<?php\nnamespace App\\Tasks;\nabstract class Task {}\n";
const COMMAND_TASK: &str = "<?php\nnamespace App\\Tasks;\nuse Illuminate\\Console\\Command;\nabstract class Task extends Command {}\n";
const NIGHTLY_TASK: &str =
    "<?php\nnamespace App\\Tasks;\nabstract class NightlyTask extends Task {}\n";

fn unknown_commands(backend: &phpantom_lsp::Backend, uri: &Uri) -> Vec<String> {
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), PRUNE_CONSUMER, &mut diags);
    messages_with_code(&diags, "invalid_laravel_command")
}

/// Write or delete `rel` on disk and report it as the client's watcher does.
async fn change_on_disk(backend: &phpantom_lsp::Backend, rel: &str, content: Option<&str>) {
    let path = workspace_path(backend, rel);
    let kind = match content {
        Some(content) => {
            let existed = path.exists();
            write_file(&path, content);
            if existed {
                FileChangeType::Changed
            } else {
                FileChangeType::Created
            }
        }
        None => {
            std::fs::remove_file(&path).unwrap();
            FileChangeType::Deleted
        }
    };
    backend
        .did_change_watched_files(DidChangeWatchedFilesParams {
            changes: vec![FileEvent {
                uri: Uri::from_file_path(&path).unwrap(),
                kind,
            }],
        })
        .await;
}

/// Editing a base class two levels up decides whether the class below it is
/// a command, without an edit to that class's own file.
#[tokio::test]
async fn editing_a_base_class_updates_the_commands_below_it() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Tasks/Task.php", PLAIN_TASK),
            ("src/Tasks/NightlyTask.php", NIGHTLY_TASK),
            ("src/Actions/Prune.php", PRUNE),
            ("src/Runner.php", PRUNE_CONSUMER),
        ],
        "src/Runner.php",
    )
    .await;
    let unknown = ["Unknown command 'tasks:prune'"];
    assert_eq!(unknown_commands(&backend, &uri), unknown);

    let task = workspace_uri(&backend, "src/Tasks/Task.php");
    open_php_str(&backend, task.as_str(), PLAIN_TASK).await;
    for (version, text, expected) in [
        (2, COMMAND_TASK, &[][..]),
        (3, PLAIN_TASK, &unknown[..]),
        (4, COMMAND_TASK, &[][..]),
    ] {
        backend
            .did_change(DidChangeTextDocumentParams {
                text_document: VersionedTextDocumentIdentifier {
                    text_document_identifier: TextDocumentIdentifier { uri: task.clone() },
                    version,
                },
                content_changes: vec![
                    TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                        TextDocumentContentChangeWholeDocument {
                            text: text.to_string(),
                        },
                    ),
                ],
            })
            .await;
        assert_eq!(unknown_commands(&backend, &uri), expected, "edit {version}");
    }
}

/// The same follows a base class created, changed, or deleted on disk.
#[tokio::test]
async fn a_base_class_changed_on_disk_updates_the_commands_below_it() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Tasks/NightlyTask.php", NIGHTLY_TASK),
            ("src/Actions/Prune.php", PRUNE),
            ("src/Runner.php", PRUNE_CONSUMER),
        ],
        "src/Runner.php",
    )
    .await;
    let unknown = ["Unknown command 'tasks:prune'"];
    assert_eq!(unknown_commands(&backend, &uri), unknown);

    for (content, expected) in [
        (Some(COMMAND_TASK), &[][..]),
        (Some(PLAIN_TASK), &unknown[..]),
        (Some(COMMAND_TASK), &[][..]),
        (None, &unknown[..]),
    ] {
        change_on_disk(&backend, "src/Tasks/Task.php", content).await;
        assert_eq!(unknown_commands(&backend, &uri), expected, "{content:?}");
    }
}

/// A command file created, changed, or deleted on disk is followed too.
#[tokio::test]
async fn a_command_changed_on_disk_is_re_indexed() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Tasks/Task.php", COMMAND_TASK),
            ("src/Tasks/NightlyTask.php", NIGHTLY_TASK),
            ("src/Runner.php", PRUNE_CONSUMER),
        ],
        "src/Runner.php",
    )
    .await;
    let unknown = ["Unknown command 'tasks:prune'"];
    let renamed = PRUNE.replace("tasks:prune", "tasks:trim");
    assert_eq!(unknown_commands(&backend, &uri), unknown);

    for (content, expected) in [
        (Some(PRUNE), &[][..]),
        (Some(renamed.as_str()), &unknown[..]),
        (Some(PRUNE), &[][..]),
        (None, &unknown[..]),
    ] {
        change_on_disk(&backend, "src/Actions/Prune.php", content).await;
        assert_eq!(unknown_commands(&backend, &uri), expected, "{content:?}");
    }
}

/// Regression: a `#[Signature]` command registered via withCommands() from an
/// arbitrary directory (here `src/Actions/`) is known. This is the real
/// Laravel pattern `bootstrap/app.php` ->withCommands([...]) that stock
/// phpantom 0.9.0 missed — the candidate filter in build_laravel_command_index
/// only scanned `*Command`-named classes or `/Console/ /Commands/ /Command/`
/// paths, so this file was never indexed and its call was falsely flagged.
#[tokio::test]
async fn signature_attribute_command_in_actions_folder_is_known() {
    let action_command = "\
<?php
namespace App\\Actions;
use Illuminate\\Console\\Attributes\\Signature;
use Illuminate\\Console\\Command;
#[Signature('app:sync-projects')]
final class SyncProject extends Command
{
    protected $description = 'Wire the projects.';
    public function handle(): void {}
}
";
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync-projects');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            // A conventionally-named command so the index is non-empty:
            // command diagnostics are skipped wholesale when nothing was
            // discovered.
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Actions/SyncProject.php", action_command),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert!(
        command_diags.is_empty(),
        "app:sync-projects is registered via withCommands() in src/Actions/, so it must not be flagged, got {command_diags:?}"
    );
}

/// Every name a command answers to is a valid `Artisan::call()` target: the
/// `#[Aliases]` attribute, the `protected $aliases` property, and Symfony's
/// inline `'name|alias'` form. A name none of them declares is still flagged.
#[tokio::test]
async fn command_aliases_are_not_flagged_as_unknown() {
    let aliased_commands = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Attributes\\Aliases;
use Illuminate\\Console\\Command;
use Symfony\\Component\\Console\\Attribute\\AsCommand;
#[Aliases(['app:b'])]
class BuildCommand extends Command
{
    protected $signature = 'app:build';
    public function handle(): void {}
}
class PurgeCommand extends Command
{
    protected $signature = 'app:purge';
    protected $aliases = ['app:p'];
    public function handle(): void {}
}
#[AsCommand(name: 'app:warm|app:w')]
class WarmCommand extends Command
{
    public function handle(): void {}
}
";
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:b');
        Artisan::call('app:p');
        Artisan::call('app:warm');
        Artisan::call('app:w');
        Artisan::call('app:nope');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/Aliased.php", aliased_commands),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert_eq!(
        command_diags.len(),
        1,
        "only app:nope is undeclared, got {command_diags:?}"
    );
    assert!(
        message_text(&command_diags[0].message).contains("app:nope"),
        "expected the unknown name to be app:nope, got {command_diags:?}"
    );
}

// ─── Signature-typed accessors ─────────────────────────────────────────────

const TYPED_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class TypedCommand extends Command
{
    protected $signature = 'app:typed {user} {slug?} {tags*} {--queue} {--format=} {--limit=10} {--id=*}';
    public function handle(): void
    {
        $user = $this->argument('user');
        $slug = $this->argument('slug');
        $tags = $this->argument('tags');
        $queue = $this->option('queue');
        $format = $this->option('format');
        $limit = $this->option('limit');
        $ids = $this->option('id');
        $unknown = $this->option('nope');
        $namedUser = $this->argument(key: 'user');
        $namedFormat = $this->option(key: 'format');
    }
}
";

const ATTRIBUTE_TYPED_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Attributes\\Signature;
use Illuminate\\Console\\Command;
#[Signature('app:attributed {--days=7}')]
class AttributedCommand extends Command
{
    public function handle(): void
    {
        $days = $this->option('days');
    }
}
";

/// Hover text for the first occurrence of `needle` in `TYPED_COMMAND`.
async fn hover_in_typed_command(
    backend: &phpantom_lsp::Backend,
    uri: &str,
    needle: &str,
) -> String {
    let position = position_after(TYPED_COMMAND, needle);
    let hover = hover_response(
        backend,
        &Uri::parse(uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    match hover.map(|h| h.contents) {
        Some(Contents::MarkupContent(markup)) => markup.value,
        _ => String::new(),
    }
}

#[tokio::test]
async fn signature_types_argument_and_option_accessors() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[("src/Console/Commands/TypedCommand.php", TYPED_COMMAND)],
        "src/Console/Commands/TypedCommand.php",
    )
    .await;
    let uri = uri.to_string();

    for (needle, expected) in [
        // `{user}` is required, so it always arrives.
        ("$user", "$user = string"),
        // `{slug?}` may be left out and carries no default.
        ("$slug", "$slug = ?string"),
        // `{tags*}` collects every value it is given.
        ("$tags", "$tags = list<string>"),
        // `{--queue}` takes no value, so it is a flag.
        ("$queue", "$queue = bool"),
        // `{--format=}` takes a value but has no default.
        ("$format", "$format = ?string"),
        // `{--limit=10}` always has a value.
        ("$limit", "$limit = string"),
        // `{--id=*}` is an array option.
        ("$ids", "$ids = list<string>"),
        // The name may be passed as a named argument.
        ("$namedUser", "$namedUser = string"),
        ("$namedFormat", "$namedFormat = ?string"),
    ] {
        let text = hover_in_typed_command(&backend, &uri, needle).await;
        assert!(
            text.contains(expected),
            "expected `{expected}` in hover for {needle}, got: {text}"
        );
    }

    // A name the signature does not declare stays on the framework's own
    // declared type rather than being invented.
    let unknown = hover_in_typed_command(&backend, &uri, "$unknown").await;
    assert!(
        !unknown.contains("bool") && !unknown.contains("string"),
        "an undeclared option must not be typed from the signature, got: {unknown}"
    );
}

#[tokio::test]
async fn an_attribute_declared_signature_types_the_accessors_too() {
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[(
            "src/Console/Commands/AttributedCommand.php",
            ATTRIBUTE_TYPED_COMMAND,
        )],
        "src/Console/Commands/AttributedCommand.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(ATTRIBUTE_TYPED_COMMAND, "$days");
    let hover = hover_response(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    let text = match hover.map(|h| h.contents) {
        Some(Contents::MarkupContent(markup)) => markup.value,
        _ => String::new(),
    };
    assert!(text.contains("$days = string"), "got: {text}");
}

#[tokio::test]
async fn a_command_that_writes_its_own_accessor_keeps_its_declared_type() {
    const OVERRIDING_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class OverridingCommand extends Command
{
    protected $signature = 'app:overriding {--flag}';
    public function option($key = null): int { return 0; }
    public function handle(): void
    {
        $flag = $this->option('flag');
    }
}
";
    let (backend, dir) = create_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[(
            "src/Console/Commands/OverridingCommand.php",
            OVERRIDING_COMMAND,
        )],
    );
    backend.initialized(InitializedParams {}).await;

    let uri = Uri::from_file_path(
        dir.path()
            .join("src/Console/Commands/OverridingCommand.php"),
    )
    .unwrap()
    .to_string();
    open_php_str(&backend, &uri, OVERRIDING_COMMAND).await;

    let position = position_after(OVERRIDING_COMMAND, "$flag");
    let hover = hover_response(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    let text = match hover.map(|h| h.contents) {
        Some(Contents::MarkupContent(markup)) => markup.value,
        _ => String::new(),
    };
    assert!(
        text.contains("$flag = int"),
        "the command's own return type wins over the signature, got: {text}"
    );
}

/// The `?? []` an `option()` call is so often given leaves `string|array{}`,
/// and the truthy guard that follows proves the string half.  Reporting the
/// empty array against a `string` parameter inside that guard is a false
/// positive on the everyday shape of a console command.
#[tokio::test]
async fn a_single_value_option_survives_a_default_and_a_truthy_guard() {
    const GUARDED_COMMAND: &str = "\
<?php
namespace App\\Console\\Commands;
use Illuminate\\Console\\Command;
class GuardedCommand extends Command
{
    protected $signature = 'app:guarded {--markets=}';
    public function handle(): void
    {
        $markets = $this->option('markets') ?? [];
        if ($markets) {
            $ids = explode(',', $markets);
        }
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[("src/Console/Commands/GuardedCommand.php", GUARDED_COMMAND)],
        "src/Console/Commands/GuardedCommand.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(GUARDED_COMMAND, "        if ($markets");
    let hover = hover_response(
        &backend,
        &Uri::parse(&uri).unwrap(),
        position.line,
        position.character,
    )
    .await;
    let text = match hover.map(|h| h.contents) {
        Some(Contents::MarkupContent(markup)) => markup.value,
        _ => String::new(),
    };
    assert!(
        text.contains("$markets = string"),
        "the guard proves the string half of `?string ?? []`, got: {text}"
    );

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, GUARDED_COMMAND, &mut diags);
    let mismatches: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "type_mismatch_argument"))
        .collect();
    assert!(
        mismatches.is_empty(),
        "explode() is handed a string inside the guard, got {mismatches:?}"
    );
}

/// Hover on a command name shows the class declaring it and what its
/// signature takes.
#[tokio::test]
async fn hover_on_a_command_name_shows_its_class_and_signature() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;

    let position = position_after(consumer, "Artisan::call('app");
    let text =
        crate::common::markup_hover_at(&backend, &uri, position.line, position.character).await;
    for expected in ["SyncCommand", "user", "--queue"] {
        assert!(text.contains(expected), "expected {expected} in {text}");
    }
}

/// Scheduling or queueing a command names it as surely as calling it does.
#[tokio::test]
async fn unknown_command_scheduled_or_queued_is_flagged() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
use Illuminate\\Support\\Facades\\Schedule;
class Runner {
    public function go(): void {
        Schedule::command('app:sync');
        Schedule::command('nope:scheduled');
        Artisan::queue('app:sync');
        Artisan::queue('nope:queued');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), consumer, &mut diags);
    let mut flagged: Vec<String> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .map(|d| message_text(&d.message).to_string())
        .collect();
    flagged.sort();
    assert_eq!(flagged.len(), 2, "{flagged:?}");
    assert!(flagged[0].contains("nope:queued"), "{flagged:?}");
    assert!(flagged[1].contains("nope:scheduled"), "{flagged:?}");
}

/// Find references on a command name lists every call naming it.
#[tokio::test]
async fn references_on_a_command_name_list_every_call() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('app:sync');
        Artisan::call('reports:build');
        Artisan::queue('app:sync');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Console/Commands/ReportCommand.php", REPORT_COMMAND),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;

    let position = position_after(consumer, "Artisan::call('app");
    let found = crate::common::find_references(&backend, &uri, position, false).await;
    let mut lines: Vec<u32> = found
        .iter()
        .filter(|location| location.uri == uri)
        .map(|location| location.range.start.line)
        .collect();
    lines.sort();
    assert_eq!(lines, vec![5, 7], "{found:?}");
}

const CONSOLE_ROUTES: &str = "\
<?php
use Illuminate\\Support\\Facades\\Artisan;
Artisan::command('inspire', function () {
    $this->comment('Stay inspired');
})->purpose('Display an inspiring quote')->hourly();
";

const CLOSURE_COMMAND_PROVIDER: &str = "\
<?php
namespace App\\Providers;
use Illuminate\\Support\\Facades\\Artisan;
use Illuminate\\Support\\ServiceProvider;
class AppServiceProvider extends ServiceProvider {
    public function boot(): void {
        Artisan::command('mail:send {user} {--queue}', function (string $user) {});
    }
}
";

/// Closure commands from `routes/console.php` (which declares no class) and
/// from a service provider are known names.
#[tokio::test]
async fn closure_commands_are_known() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('inspire');
        Artisan::call('mail:send', ['user' => 1]);
        Artisan::call('does:not-exist');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("routes/console.php", CONSOLE_ROUTES),
            (
                "src/Providers/AppServiceProvider.php",
                CLOSURE_COMMAND_PROVIDER,
            ),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, consumer, &mut diags);

    let command_diags: Vec<&Diagnostic> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .collect();
    assert_eq!(command_diags.len(), 1, "{command_diags:?}");
    assert!(
        message_text(&command_diags[0].message).contains("does:not-exist"),
        "{:?}",
        command_diags[0].message
    );
}

#[tokio::test]
async fn closure_command_resolves_to_its_registration() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('inspire');
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("routes/console.php", CONSOLE_ROUTES),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;

    let position = position_after(consumer, "Artisan::call('insp");
    let result = goto_definition_at(&backend, &uri, position.line, position.character).await;
    let Some(DefinitionResponse::Definition(Definition::Location(location))) = result else {
        panic!("inspire should resolve to one location, got {result:?}");
    };
    assert!(
        location.uri.as_str().ends_with("/routes/console.php"),
        "{location:?}"
    );
    assert_eq!(location.range.start, Position::new(2, 18));
}

#[tokio::test]
async fn closure_command_parameter_keys_complete() {
    let consumer = "\
<?php
namespace App;
use Illuminate\\Support\\Facades\\Artisan;
class Runner {
    public function go(): void {
        Artisan::call('mail:send', ['']);
    }
}
";
    let (backend, _dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            (
                "src/Providers/AppServiceProvider.php",
                CLOSURE_COMMAND_PROVIDER,
            ),
            ("src/Runner.php", consumer),
        ],
        "src/Runner.php",
    )
    .await;
    let uri = uri.to_string();

    let position = position_after(consumer, "['");
    let labels = complete_at(&backend, &uri, position).await;
    assert!(labels.contains(&"user".to_string()), "got {labels:?}");
    assert!(labels.contains(&"--queue".to_string()), "got {labels:?}");
}

const SCHEDULE_CLASSES: &str = "\
<?php
namespace Illuminate\\Console\\Scheduling;
class Event {
    public function daily(): static { return $this; }
}
/** @mixin Schedule */
class PendingEventAttributes {
    public function daily(): static { return $this; }
}
class Schedule {
    public function command($command, array $parameters = []): Event {}
    public function pending(): PendingEventAttributes {}
}
";

/// A workspace with a scheduling class whose `schedule()` method has
/// `body`, opened.
async fn schedule_workspace(
    body: &str,
) -> (phpantom_lsp::Backend, tempfile::TempDir, String, String) {
    let kernel = format!(
        "\
<?php
namespace App\\Console;
use Illuminate\\Console\\Scheduling\\Schedule;
class Unrelated {{
    public function command(string $name, array $parameters = []): void {{}}
}}
class Kernel {{
    protected function schedule(Schedule $schedule, ?Schedule $nullable, Unrelated $unrelated): void {{
{body}
    }}
}}
"
    );
    let (backend, dir, uri) = create_initialized_psr4_workspace(
        LARAVEL_SRC_COMPOSER,
        &[
            ("src/Console/Commands/SyncCommand.php", SYNC_COMMAND),
            ("src/Schedule.php", SCHEDULE_CLASSES),
            ("src/Console/Kernel.php", &kernel),
        ],
        "src/Console/Kernel.php",
    )
    .await;
    open_php_str(
        &backend,
        Uri::from_file_path(dir.path().join("src/Schedule.php"))
            .unwrap()
            .as_ref(),
        SCHEDULE_CLASSES,
    )
    .await;
    (backend, dir, uri.to_string(), kernel)
}

#[tokio::test]
async fn schedule_instance_command_name_navigates_and_hovers() {
    let (backend, _dir, uri, kernel) =
        schedule_workspace("        $schedule->command('app:sync 1 --queue')->daily();").await;
    let position = position_after(&kernel, "->command('app");
    let parsed = Uri::parse(&uri).unwrap();

    let target = goto_definition_at(&backend, &parsed, position.line, position.character)
        .await
        .expect("the command name should resolve");
    assert!(
        format!("{target:?}").contains("SyncCommand.php"),
        "should jump to SyncCommand.php, got {target:?}"
    );
    let hover = hover_response(&backend, &parsed, position.line, position.character)
        .await
        .expect("the command name should hover");
    assert!(format!("{hover:?}").contains("app:sync"), "got {hover:?}");
}

/// Only a schedule's `command()` names an Artisan command, whichever way the
/// schedule is reached and however the argument is written.
#[tokio::test]
async fn unknown_command_on_a_schedule_instance_is_flagged() {
    let (backend, _dir, uri, kernel) = schedule_workspace(
        "        $schedule->command('app:sync');
        $schedule->command('nope:one --force');
        $nullable?->command(parameters: [], command: 'nope:two');
        $schedule->pending()->daily()->command('nope:three');
        $schedule->command($nullable ? 'app:sync' : 'nope:four');
        $schedule->command(($a ?? 'nope:five'));
        $schedule->command(match (true) { true => 'app:sync', default => 'nope:six' });
        $unrelated->command('ignored');",
    )
    .await;
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(&uri, &kernel, &mut diags);
    let flagged: Vec<String> = diags
        .iter()
        .filter(|d| matches!(&d.code, Some(Code::String(c)) if c == "invalid_laravel_command"))
        .map(|d| message_text(&d.message).to_string())
        .collect();
    assert_eq!(flagged.len(), 6, "{flagged:?}");
    for name in ["one", "two", "three", "four", "five", "six"] {
        let name = format!("'nope:{name}'");
        assert!(
            flagged.iter().any(|message| message.contains(&name)),
            "{name} should be flagged, got {flagged:?}"
        );
    }
}

#[tokio::test]
async fn schedule_instance_completes_command_names_and_parameters() {
    let (backend, _dir, uri, kernel) = schedule_workspace(
        "        $schedule->command('');
        $nullable?->command(command: '');
        $unrelated->command('');
        $schedule->command('app:sync', ['']);
        $unrelated->command('app:sync', ['']);",
    )
    .await;
    for (needle, label, offered) in [
        ("$schedule->command('", "app:sync", true),
        ("$nullable?->command(command: '", "app:sync", true),
        ("$unrelated->command('", "app:sync", false),
        ("$schedule->command('app:sync', ['", "--queue", true),
        ("$unrelated->command('app:sync', ['", "--queue", false),
    ] {
        let labels = complete_at(&backend, &uri, position_after(&kernel, needle)).await;
        assert_eq!(
            labels.iter().any(|l| l == label),
            offered,
            "{needle} gave {labels:?}"
        );
    }
}
