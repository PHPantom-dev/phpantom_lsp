use criterion::{BatchSize, Criterion, criterion_group, criterion_main};
use phpantom_lsp::Backend;
use std::{fmt::Write as _, fs, hint::black_box, path::Path};
use tower_lsp_server::{LanguageServer, gen_lsp_types::*};

/// Sections in the generated application, each with `PAGES` routes, views,
/// config keys, and translation keys.
const SECTIONS: usize = 30;
const PAGES: usize = 10;
const PHP_PATH: &str = "app/Links.php";
const BLADE_PATH: &str = "resources/views/catalog.blade.php";

const PHP: &str = "<?php
route('section17.');
config('section17.');
view('section17.');
__('section17.');
";

const BLADE: &str = r#"@php
/**
 * @bladestan-signature
 * @var string $heading
 * @var \App\Product $product
 */
@endphp
<h1>{{ $hea }}</h1>
<p>{{ $product->display }}</p>
"#;

fn generate_application(root: &Path) {
    for dir in ["routes", "config", "lang/en", "resources/views", "app"] {
        fs::create_dir_all(root.join(dir)).unwrap();
    }
    fs::write(
        root.join("composer.json"),
        r#"{"require":{"laravel/framework":"^11.0"},"autoload":{"psr-4":{"App\\":"app/"}}}"#,
    )
    .unwrap();
    fs::write(
        root.join("app/Product.php"),
        "<?php\nnamespace App;\nclass Product { public string $displayName; }\n",
    )
    .unwrap();
    fs::write(root.join(PHP_PATH), PHP).unwrap();
    fs::write(root.join(BLADE_PATH), BLADE).unwrap();

    let mut routes = String::from("<?php\nuse Illuminate\\Support\\Facades\\Route;\n");
    for section in 0..SECTIONS {
        let views = root.join(format!("resources/views/section{section}"));
        fs::create_dir(&views).unwrap();
        let mut config = String::from("<?php\nreturn [\n");
        let mut translations = String::from("<?php\nreturn [\n");
        for page in 0..PAGES {
            writeln!(
                routes,
                "Route::get('/section{section}/{page}', fn () => view('section{section}.page{page}'))->name('section{section}.show{page}');"
            )
            .unwrap();
            writeln!(config, "    'limit{page}' => {page},").unwrap();
            writeln!(translations, "    'title{page}' => 'Page {page}',").unwrap();
            fs::write(views.join(format!("page{page}.blade.php")), "<p>Page</p>\n").unwrap();
        }
        config.push_str("];\n");
        translations.push_str("];\n");
        fs::write(root.join(format!("config/section{section}.php")), config).unwrap();
        fs::write(
            root.join(format!("lang/en/section{section}.php")),
            translations,
        )
        .unwrap();
    }
    fs::write(root.join("routes/web.php"), routes).unwrap();
}

async fn open_document(backend: &Backend, path: &Path, language: &str, text: &str) -> Uri {
    let uri = Uri::from_file_path(path).unwrap();
    backend
        .did_open(DidOpenTextDocumentParams {
            text_document: TextDocumentItem {
                uri: uri.clone(),
                language_id: language.to_owned().into(),
                version: 1,
                text: text.to_owned(),
            },
        })
        .await;
    uri
}

fn bench_laravel_name_completion(c: &mut Criterion) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(dir.path()).unwrap();
    generate_application(&root);
    let (mappings, _) = phpantom_lsp::composer::parse_composer_json(&root);
    let backend = Backend::new_test_with_workspace(root.clone(), mappings);
    runtime.block_on(backend.initialized(InitializedParams {}));
    let php = runtime.block_on(open_document(&backend, &root.join(PHP_PATH), "php", PHP));
    let blade = runtime.block_on(open_document(
        &backend,
        &root.join(BLADE_PATH),
        "blade",
        BLADE,
    ));

    let mut group = c.benchmark_group("laravel_name_completion");
    // (benchmark, document, its text, the text the cursor follows, a
    // suggestion the completion must offer)
    for (name, uri, source, prefix, expected) in [
        (
            "route_name",
            &php,
            PHP,
            "route('section17.",
            "section17.show7",
        ),
        (
            "config_key",
            &php,
            PHP,
            "config('section17.",
            "section17.limit7",
        ),
        (
            "view_name",
            &php,
            PHP,
            "view('section17.",
            "section17.page7",
        ),
        (
            "translation_key",
            &php,
            PHP,
            "__('section17.",
            "section17.title7",
        ),
        ("blade_variable", &blade, BLADE, "{{ $hea", "$heading"),
        (
            "blade_member",
            &blade,
            BLADE,
            "$product->display",
            "displayName",
        ),
    ] {
        let (before, _) = source.split_once(prefix).unwrap();
        let params = CompletionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position: Position::new(
                    before.matches('\n').count() as u32,
                    (before.rsplit('\n').next().unwrap().len() + prefix.len()) as u32,
                ),
            },
            work_done_progress_params: Default::default(),
            partial_result_params: Default::default(),
            context: None,
        };
        let request = || {
            runtime
                .block_on(backend.completion(params.clone()))
                .unwrap()
        };
        let items = match request().expect("completion should return a response") {
            CompletionResponse::CompletionItemList(items) => items,
            CompletionResponse::CompletionList(list) => list.items,
        };
        assert!(
            items.iter().any(|item| item.label == expected),
            "{name}: missing {expected} among {items:?}"
        );

        group.bench_function(name, |b| {
            b.iter_batched(
                || backend.clear_completion_cache(),
                |()| black_box(request()),
                BatchSize::PerIteration,
            )
        });
    }
    group.finish();
}

criterion_group!(benches, bench_laravel_name_completion);
criterion_main!(benches);
