//! Livewire component names outside the `<livewire:…>` tag's class lookup:
//! view-based components (Livewire 4's single-file and multi-file ones, and
//! Volt's), the page routes `Route::livewire()` and `Volt::route()` bind,
//! and the members a component's view names in `wire:` attributes.

use crate::common::{
    LIVEWIRE_COMPONENT_STUB, completion_response, create_psr4_workspace, goto_definition_at,
    hover_on, initialize_with_resource_operations, labels, message_text, open_document,
    workspace_uri,
};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

/// A Laravel application whose Livewire base class is the stub under
/// `stubs/`.
const COMPOSER: &str = r#"{
    "require": { "laravel/framework": "^11.0" },
    "autoload": { "psr-4": {
        "App\\": "app/",
        "Livewire\\": "stubs/Livewire/"
    } }
}"#;

const COUNTER: &str = "<?php\nnamespace App\\Livewire;\n\
    use Livewire\\Component;\n\
    class Counter extends Component {\n\
        public int $count = 0;\n\
        public string $label = '';\n\
        protected string $hidden = '';\n\
        public static int $instances = 0;\n\
        public function mount(int $start = 0) {}\n\
        public function updatedLabel() {}\n\
        public function increment() {}\n\
        public function delete(int $id) {}\n\
        private function secret() {}\n\
        public static function make() {}\n\
        public function render() { return view('livewire.counter'); }\n\
    }\n";

/// A component that answers calls of its own through `__call`.
const MAGIC: &str = "<?php\nnamespace App\\Livewire;\n\
    use Livewire\\Component;\n\
    class Magic extends Component {\n\
        public function __call($method, $params) {}\n\
        public function render() {}\n\
    }\n";

/// Livewire 4 installed: its provider merges its own config, whose component
/// locations and namespaces are where view-based components live.
const LIVEWIRE_4: [(&str, &str); 3] = [
    (
        "bootstrap/providers.php",
        "<?php\nreturn [\n    Livewire\\LivewireServiceProvider::class,\n];\n",
    ),
    (
        "stubs/Livewire/LivewireServiceProvider.php",
        "<?php\nnamespace Livewire;\n\
         class LivewireServiceProvider {\n\
             public function register(): void {\n\
                 $this->mergeConfigFrom(__DIR__.'/../config/livewire.php', 'livewire');\n\
             }\n\
         }\n",
    ),
    (
        "stubs/config/livewire.php",
        "<?php\nreturn [\n\
            'component_locations' => [resource_path('views/components'), resource_path('views/livewire')],\n\
            'component_namespaces' => ['pages' => resource_path('views/pages')],\n\
        ];\n",
    ),
];

/// The view-based components [`LIVEWIRE_4`] puts in reach: a single-file
/// one behind Livewire's marker, an index one, a multi-file one, one under
/// the `pages` namespace, and a plain anonymous Blade component that is
/// not a Livewire component at all.
const VIEW_BASED: [(&str, &str); 6] = [
    (
        "resources/views/livewire/\u{26A1}greeting.blade.php",
        "<?php\nuse Livewire\\Component;\nnew class extends Component {\n    public string $name = '';\n};\n?>\n<p>Hi</p>\n",
    ),
    (
        "resources/views/livewire/admin/stats/index.blade.php",
        "<?php new #[Lazy] class extends Livewire\\Component {}; ?>\n<p>Stats</p>\n",
    ),
    (
        "resources/views/components/\u{26A1}card/card.blade.php",
        "<p>Card</p>\n",
    ),
    (
        "resources/views/components/\u{26A1}card/card.php",
        "<?php\nnew class extends Livewire\\Component {};\n",
    ),
    (
        "resources/views/pages/dashboard.blade.php",
        "<?php new class extends Livewire\\Component {}; ?>\n<p>Dashboard</p>\n",
    ),
    (
        "resources/views/components/alert.blade.php",
        "<p>Alert</p>\n",
    ),
];

async fn start(
    files: &[(&str, &str)],
    open: (&str, &str, &str),
) -> (Backend, tempfile::TempDir, Uri) {
    let mut all: Vec<(&str, &str)> = vec![
        ("stubs/Livewire/Component.php", LIVEWIRE_COMPONENT_STUB),
        ("app/Livewire/Counter.php", COUNTER),
        ("app/Livewire/Magic.php", MAGIC),
    ];
    all.extend_from_slice(files);
    all.push((open.0, open.2));
    let (backend, dir) = create_psr4_workspace(COMPOSER, &all);
    initialize_with_resource_operations(&backend).await;
    backend.initialized(InitializedParams {}).await;
    let uri = workspace_uri(&backend, open.0);
    open_document(&backend, &uri, open.1, open.2).await;
    (backend, dir, uri)
}

/// A template open at `path`, in a project with [`LIVEWIRE_4`] and
/// [`VIEW_BASED`].
async fn blade(path: &str, template: &str) -> (Backend, tempfile::TempDir, Uri) {
    let mut files = LIVEWIRE_4.to_vec();
    files.extend_from_slice(&VIEW_BASED);
    start(&files, (path, "blade", template)).await
}

async fn complete(backend: &Backend, uri: &Uri, line: u32, character: u32) -> Vec<CompletionItem> {
    match completion_response(
        backend,
        uri,
        line,
        character,
        Some(CompletionContext {
            trigger_kind: CompletionTriggerKind::Invoked,
            trigger_character: None,
        }),
    )
    .await
    {
        Some(CompletionResponse::CompletionItemList(items)) => items,
        Some(CompletionResponse::CompletionList(list)) => list.items,
        None => Vec::new(),
    }
}

/// The file go-to-definition lands in, relative to the workspace, and the
/// line it lands on.
async fn definition(
    backend: &Backend,
    dir: &tempfile::TempDir,
    uri: &Uri,
    line: u32,
    character: u32,
) -> Option<(String, u32)> {
    let location = match goto_definition_at(backend, uri, line, character).await? {
        DefinitionResponse::Definition(Definition::Location(location)) => location,
        DefinitionResponse::Definition(Definition::LocationList(locations)) => {
            locations.into_iter().next()?
        }
        DefinitionResponse::DefinitionLinkList(links) => {
            let link = links.into_iter().next()?;
            Location {
                uri: link.target_uri,
                range: link.target_selection_range,
            }
        }
    };
    let target = dunce::canonicalize(location.uri.to_file_path().unwrap()).unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    let relative = target
        .strip_prefix(&root)
        .ok()?
        .to_string_lossy()
        .replace('\\', "/");
    Some((relative, location.range.start.line))
}

/// The reports with a code ending in one of `suffixes`, as `(code, message,
/// line, column)`.
fn reports(
    backend: &Backend,
    uri: &Uri,
    content: &str,
    suffixes: &[&str],
) -> Vec<(String, String, u32, u32)> {
    let content = backend
        .blade_virtual_php(uri.as_str())
        .unwrap_or_else(|| content.to_string());
    let mut diags = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), &content, &mut diags);
    diags
        .into_iter()
        .filter_map(|d| match &d.code {
            Some(Code::String(code)) if suffixes.iter().any(|suffix| code.ends_with(suffix)) => {
                Some((
                    code.clone(),
                    message_text(&d.message).to_string(),
                    d.range.start.line,
                    d.range.start.character,
                ))
            }
            _ => None,
        })
        .collect()
}

// ─── View-based components ──────────────────────────────────────────────────

/// Every layout Livewire 4's finder reads, and nothing that is only an
/// anonymous Blade component.
#[tokio::test]
async fn a_livewire_tag_offers_view_based_components() {
    let template = "<livewire:";
    let (backend, _dir, uri) = blade("resources/views/page.blade.php", template).await;
    let items = complete(&backend, &uri, 0, 10).await;
    assert_eq!(
        labels(&items),
        vec![
            "admin.stats",
            "admin.stats.index",
            "card",
            "counter",
            "greeting",
            "magic",
            "pages::dashboard",
        ]
    );
    let greeting = items.iter().find(|item| item.label == "greeting").unwrap();
    assert_eq!(greeting.kind, Some(CompletionItemKind::File));
}

#[tokio::test]
async fn a_view_based_tag_leads_to_the_file_holding_its_class() {
    let template = "<livewire:greeting />\n<livewire:card />\n<livewire:pages::dashboard />\n";
    let (backend, dir, uri) = blade("resources/views/page.blade.php", template).await;
    assert_eq!(
        definition(&backend, &dir, &uri, 0, 12).await,
        Some((
            "resources/views/livewire/\u{26A1}greeting.blade.php".to_string(),
            0
        ))
    );
    assert_eq!(
        definition(&backend, &dir, &uri, 1, 12).await,
        Some((
            "resources/views/components/\u{26A1}card/card.php".to_string(),
            0
        ))
    );
    assert_eq!(
        definition(&backend, &dir, &uri, 2, 14).await,
        Some(("resources/views/pages/dashboard.blade.php".to_string(), 0))
    );
}

/// Volt mounts `resources/views/livewire` and `resources/views/pages`, and
/// a component written with its functional API carries no `new class`.
#[tokio::test]
async fn a_volt_component_is_found_in_volts_mounts() {
    let template = "<livewire:hello />\n<livewire:helo />\n";
    let (backend, dir, uri) = start(
        &[
            (
                "stubs/Livewire/Volt/Volt.php",
                "<?php\nnamespace Livewire\\Volt;\nclass Volt {}\n",
            ),
            (
                "resources/views/livewire/hello.blade.php",
                "<?php\nuse function Livewire\\Volt\\{state};\nstate(['name' => '']);\n?>\n<p>{{ $name }}</p>\n",
            ),
        ],
        ("resources/views/page.blade.php", "blade", template),
    )
    .await;
    assert_eq!(
        definition(&backend, &dir, &uri, 0, 12).await,
        Some(("resources/views/livewire/hello.blade.php".to_string(), 0))
    );
    let reported: Vec<String> = reports(&backend, &uri, template, &["_component"])
        .into_iter()
        .map(|(_, message, _, _)| message)
        .collect();
    assert_eq!(
        reported,
        vec!["Unknown Livewire component 'helo'".to_string()]
    );
}

/// A new component file is usually created empty, so its class arrives in
/// an edit to a template the index already holds.
#[tokio::test]
async fn a_template_edited_into_a_component_becomes_one() {
    let path = "resources/views/livewire/later.blade.php";
    let (backend, dir, uri) = blade(path, "<livewire:later />\n").await;
    assert_eq!(definition(&backend, &dir, &uri, 0, 12).await, None);

    let content = "<?php new class extends Livewire\\Component {}; ?>\n<livewire:later />\n";
    std::fs::write(uri.to_file_path().unwrap(), content).unwrap();
    backend
        .did_change(DidChangeTextDocumentParams {
            text_document: VersionedTextDocumentIdentifier {
                text_document_identifier: TextDocumentIdentifier { uri: uri.clone() },
                version: 2,
            },
            content_changes: vec![
                TextDocumentContentChangeEvent::TextDocumentContentChangeWholeDocument(
                    TextDocumentContentChangeWholeDocument {
                        text: content.to_string(),
                    },
                ),
            ],
        })
        .await;
    assert_eq!(
        definition(&backend, &dir, &uri, 1, 12).await,
        Some((path.to_string(), 0))
    );
}

// ─── Route::livewire() and Volt::route() ────────────────────────────────────

const ROUTES: &str = "<?php\n\
    use Illuminate\\Support\\Facades\\Route;\n\
    use Livewire\\Volt\\Volt;\n\
    Route::livewire('/counter', 'counter');\n\
    Route::livewire('/greeting', 'greeting');\n\
    Volt::route('/stats', 'admin.stats');\n\
    Route::livewire('/typo', 'countr');\n\
    Volt::route('/other', 'pages::dashbord');\n\
    Route::livewire('/class', 'App\\Livewire\\Counter');\n\
    Route::livewire('/new', '');\n";

async fn routes() -> (Backend, tempfile::TempDir, Uri) {
    let mut files = LIVEWIRE_4.to_vec();
    files.extend_from_slice(&VIEW_BASED);
    start(&files, ("routes/web.php", "php", ROUTES)).await
}

#[tokio::test]
async fn a_page_route_names_a_component() {
    let (backend, dir, uri) = routes().await;
    assert_eq!(
        definition(&backend, &dir, &uri, 3, 30).await,
        Some(("app/Livewire/Counter.php".to_string(), 3))
    );
    assert_eq!(
        definition(&backend, &dir, &uri, 4, 31).await,
        Some((
            "resources/views/livewire/\u{26A1}greeting.blade.php".to_string(),
            0
        ))
    );
    assert_eq!(
        definition(&backend, &dir, &uri, 5, 26).await,
        Some((
            "resources/views/livewire/admin/stats/index.blade.php".to_string(),
            0
        ))
    );
}

#[tokio::test]
async fn a_page_route_completes_component_names() {
    let (backend, _dir, uri) = routes().await;
    let items = complete(&backend, &uri, 9, 25).await;
    let labels = labels(&items);
    for expected in ["counter", "greeting", "card", "pages::dashboard"] {
        assert!(
            labels.contains(&expected),
            "{expected} missing from {labels:?}"
        );
    }
    assert!(!labels.contains(&"alert"), "{labels:?}");
}

#[tokio::test]
async fn a_page_route_naming_nothing_is_reported() {
    let (backend, _dir, uri) = routes().await;
    let reported: Vec<(String, u32)> = reports(&backend, &uri, ROUTES, &["_component"])
        .into_iter()
        .map(|(_, message, line, _)| (message, line))
        .collect();
    assert_eq!(
        reported,
        vec![
            ("Unknown Livewire component 'countr'".to_string(), 6),
            (
                "Unknown Livewire component 'pages::dashbord'".to_string(),
                7
            ),
        ]
    );
}

// ─── wire: attributes ───────────────────────────────────────────────────────

const COUNTER_VIEW: &str = "resources/views/livewire/counter.blade.php";

#[tokio::test]
async fn wire_values_name_members_of_the_component() {
    let template = "<div>\n\
        <input wire:model.live=\"label\">\n\
        <button wire:click=\"increment\" wire:keydown.enter=\"delete(3)\">+</button>\n\
        <button wire:click=\"$refresh\" wire:submit=\"dispatch('saved')\">r</button>\n\
        <button wire:click=\"decrement\">-</button>\n\
        <input wire:model=\"labell\">\n\
        <input wire:model=\"hidden\">\n\
        <button wire:click=\"secret\">s</button>\n\
        </div>\n";
    let (backend, _dir, uri) = start(&[], (COUNTER_VIEW, "blade", template)).await;
    assert_eq!(
        reports(&backend, &uri, template, &["_property", "_action"]),
        vec![
            (
                "invalid_livewire_action".to_string(),
                "Public method 'decrement' not found on Livewire component App\\Livewire\\Counter"
                    .to_string(),
                4,
                20
            ),
            (
                "invalid_livewire_property".to_string(),
                "Public property '$labell' not found on Livewire component App\\Livewire\\Counter"
                    .to_string(),
                5,
                19
            ),
            (
                "invalid_livewire_property".to_string(),
                "Public property '$hidden' not found on Livewire component App\\Livewire\\Counter"
                    .to_string(),
                6,
                19
            ),
            (
                "invalid_livewire_action".to_string(),
                "Public method 'secret' not found on Livewire component App\\Livewire\\Counter"
                    .to_string(),
                7,
                20
            ),
        ]
    );
}

/// What completes is what the component offers its view: neither the
/// lifecycle hooks Livewire refuses to call, nor the framework's own API.
#[tokio::test]
async fn wire_values_complete_the_components_members() {
    let template = "<button wire:click=\"\"></button>\n<input wire:model=\"\">\n";
    let (backend, _dir, uri) = start(&[], (COUNTER_VIEW, "blade", template)).await;
    assert_eq!(
        labels(&complete(&backend, &uri, 0, 20).await),
        vec!["delete", "increment"]
    );
    assert_eq!(
        labels(&complete(&backend, &uri, 1, 19).await),
        vec!["count", "label"]
    );
}

#[tokio::test]
async fn a_wire_value_leads_to_the_member() {
    let template = "<button wire:click=\"increment\"></button>\n<input wire:model=\"label\">\n";
    let (backend, dir, uri) = start(&[], (COUNTER_VIEW, "blade", template)).await;
    assert_eq!(
        definition(&backend, &dir, &uri, 0, 22).await,
        Some(("app/Livewire/Counter.php".to_string(), 10))
    );
    assert_eq!(
        definition(&backend, &dir, &uri, 1, 21).await,
        Some(("app/Livewire/Counter.php".to_string(), 5))
    );
}

/// A component that handles calls through its own `__call` answers any
/// action, and a template no component renders has no members to check.
#[tokio::test]
async fn wire_values_are_judged_only_where_they_can_be() {
    let template = "<button wire:click=\"anything\"></button>\n";
    let (backend, _dir, uri) = start(
        &[],
        (
            "resources/views/livewire/magic.blade.php",
            "blade",
            template,
        ),
    )
    .await;
    assert!(reports(&backend, &uri, template, &["_action"]).is_empty());

    let (backend, _dir, uri) =
        start(&[], ("resources/views/plain.blade.php", "blade", template)).await;
    assert!(reports(&backend, &uri, template, &["_action"]).is_empty());
}

// ─── A single-file component's own class ────────────────────────────────────

const TODOS_VIEW: &str = "resources/views/livewire/\u{26A1}todos.blade.php";

const TODOS: &str = "<?php\n\
use Livewire\\Component;\n\
\n\
new class extends Component {\n\
    /** @var list<string> */ public array $todos = [];\n\
\n\
    public function add(): void { $this->todos[] = ''; }\n\
};\n\
?>\n\
\n\
<button wire:click=\"add\">Add</button>\n\
<button wire:click=\"remove\">Remove</button>\n\
@foreach ($todos as $todo) {{ $todo }} @endforeach\n\
{{ count($this->todos) }}\n";

/// The template renders with the class its `<?php` block declares bound to
/// `$this` and its public properties as variables, and the class's own
/// methods see the class as `$this`.
#[tokio::test]
async fn a_single_file_component_renders_with_its_own_class() {
    let (backend, _dir, uri) = blade(TODOS_VIEW, TODOS).await;
    assert_eq!(
        reports(
            &backend,
            &uri,
            TODOS,
            &[
                "_variable",
                "_member_access",
                "_property",
                "_action",
                "_class"
            ]
        )
        .into_iter()
        .map(|(code, message, line, _)| (code, message, line))
        .collect::<Vec<_>>(),
        vec![(
            "invalid_livewire_action".to_string(),
            "Public method 'remove' not found on the Livewire component".to_string(),
            11
        )]
    );
    assert_eq!(labels(&complete(&backend, &uri, 10, 20).await), vec!["add"]);
    assert_eq!(
        labels(&complete(&backend, &uri, 13, 16).await)
            .into_iter()
            .filter(|label| *label == "todos")
            .count(),
        1
    );
    let hover = hover_on(&backend, &uri, TODOS, "$todo }}");
    let hover = hover.await;
    assert!(hover.contains("$todo = string"), "{hover}");
}

/// A `<livewire:…>` tag naming a single-file component takes its public
/// properties as attributes, as one naming a class-based component does.
#[tokio::test]
async fn a_tag_naming_a_single_file_component_offers_its_properties() {
    let template = "<livewire:greeting  />\n";
    let mut files = LIVEWIRE_4.to_vec();
    files.extend_from_slice(&VIEW_BASED);
    let (backend, _dir, uri) = start(
        &files,
        ("resources/views/page.blade.php", "blade", template),
    )
    .await;
    // The class is the one the component's template declares, so it is
    // known once the workspace index has parsed that template.
    backend.ensure_workspace_indexed();
    let items = complete(&backend, &uri, 0, 19).await;
    let labels = labels(&items);
    assert!(labels.contains(&"name"), "{labels:?}");
    assert!(labels.contains(&":name"), "{labels:?}");
}

// ─── A multi-file component's class ─────────────────────────────────────────

const STEPS_CLASS_PATH: &str = "resources/views/components/\u{26A1}steps/steps.php";

const STEPS_VIEW_PATH: &str = "resources/views/components/\u{26A1}steps/steps.blade.php";

const STEPS_CLASS: &str = "<?php\n\
use Livewire\\Component;\n\
\n\
new class extends Component {\n\
    /** @var list<string> */ public array $steps = [];\n\
\n\
    public function add(): void { $this->steps[] = ''; }\n\
};\n";

const STEPS_VIEW: &str = "<button wire:click=\"add\">Add</button>\n\
<button wire:click=\"remove\">Remove</button>\n\
@foreach ($steps as $step) {{ $step }} @endforeach\n\
{{ count($this->steps) }}\n";

/// [`LIVEWIRE_4`] and [`VIEW_BASED`], with the class of the multi-file
/// component `steps`, whose view each test writes itself.
fn with_steps() -> Vec<(&'static str, &'static str)> {
    let mut files = LIVEWIRE_4.to_vec();
    files.extend_from_slice(&VIEW_BASED);
    files.push((STEPS_CLASS_PATH, STEPS_CLASS));
    files
}

/// The view renders with the class the PHP file beside it declares bound
/// to `$this` and its public properties as variables, as a single-file
/// component's template does with its own.
#[tokio::test]
async fn a_multi_file_component_view_renders_with_its_class() {
    let (backend, dir, uri) = start(&with_steps(), (STEPS_VIEW_PATH, "blade", STEPS_VIEW)).await;
    assert_eq!(
        reports(
            &backend,
            &uri,
            STEPS_VIEW,
            &[
                "_variable",
                "_member_access",
                "_property",
                "_action",
                "_class"
            ]
        )
        .into_iter()
        .map(|(code, message, line, _)| (code, message, line))
        .collect::<Vec<_>>(),
        vec![(
            "invalid_livewire_action".to_string(),
            "Public method 'remove' not found on the Livewire component".to_string(),
            1
        )]
    );
    assert_eq!(labels(&complete(&backend, &uri, 0, 20).await), vec!["add"]);
    let hover = hover_on(&backend, &uri, STEPS_VIEW, "$step }}").await;
    assert!(hover.contains("$step = string"), "{hover}");
    assert_eq!(
        definition(&backend, &dir, &uri, 0, 21).await,
        Some((STEPS_CLASS_PATH.to_string(), 6))
    );
}

/// An edit to the class reaches the view.
#[tokio::test]
async fn a_multi_file_component_view_follows_its_class() {
    let (backend, _dir, uri) = start(&with_steps(), (STEPS_VIEW_PATH, "blade", STEPS_VIEW)).await;
    assert_eq!(reports(&backend, &uri, STEPS_VIEW, &["_action"]).len(), 1);

    let class_uri = workspace_uri(&backend, STEPS_CLASS_PATH);
    let edited = STEPS_CLASS.replace(
        "public function add",
        "public function remove(): void {}\n    public function add",
    );
    open_document(&backend, &class_uri, "php", &edited).await;
    assert_eq!(
        reports(&backend, &uri, STEPS_VIEW, &["_action"]),
        Vec::<(String, String, u32, u32)>::new()
    );
}

/// A `<livewire:…>` tag naming a multi-file component takes its public
/// properties as attributes.
#[tokio::test]
async fn a_tag_naming_a_multi_file_component_offers_its_properties() {
    let template = "<livewire:steps  />\n";
    let mut files = with_steps();
    files.push((STEPS_VIEW_PATH, STEPS_VIEW));
    let (backend, _dir, uri) = start(
        &files,
        ("resources/views/page.blade.php", "blade", template),
    )
    .await;
    let items = complete(&backend, &uri, 0, 16).await;
    let labels = labels(&items);
    assert!(labels.contains(&"steps"), "{labels:?}");
    assert!(labels.contains(&":steps"), "{labels:?}");
    assert!(reports(&backend, &uri, template, &["_class"]).is_empty());
}
