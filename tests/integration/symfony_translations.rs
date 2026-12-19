//! Symfony translation keys and domains, from the YAML and XLIFF catalogues
//! that declare them to the PHP and Twig that translate them.

#[cfg(feature = "twig")]
use crate::common::{completion_labels, position_in, uri_for};
use crate::common::{create_psr4_workspace, hover_on, message_text, open_document};
use phpantom_lsp::Backend;
use tower_lsp_server::LanguageServer;
use tower_lsp_server::gen_lsp_types::*;

const COMPOSER: &str = r#"{
    "require": { "symfony/framework-bundle": "^7.3" },
    "autoload": { "psr-4": {
        "App\\": "src/",
        "Symfony\\Component\\Translation\\": "stubs/translation/",
        "Symfony\\Contracts\\Translation\\": "stubs/translation-contracts/"
    } }
}"#;

/// Just enough of the translator for the type engine to tell it from any
/// other receiver.
const STUBS: &[(&str, &str)] = &[
    (
        "stubs/translation-contracts/TranslatorInterface.php",
        "<?php\nnamespace Symfony\\Contracts\\Translation;\ninterface TranslatorInterface {\n    public function trans(string $id, array $parameters = [], ?string $domain = null, ?string $locale = null): string;\n}\n",
    ),
    (
        "stubs/translation/TranslatableMessage.php",
        "<?php\nnamespace Symfony\\Component\\Translation;\nclass TranslatableMessage {\n    public function __construct(string $message, array $parameters = [], ?string $domain = null) {}\n}\n",
    ),
];

const MESSAGES_YAML: &str = "demo:
    title: Demo
    card: Card
";

const ADMIN_YAML: &str = "demo:
    title: Admin demo
";

const VALIDATORS_XLF: &str = r#"<?xml version="1.0"?>
<xliff version="1.2">
  <file source-language="en" datatype="plaintext" original="file.ext">
    <body>
      <trans-unit id="1" resname="user.invalid_email">
        <source>user.invalid_email</source>
      </trans-unit>
    </body>
  </file>
</xliff>
"#;

const CONTROLLER_PHP: &str = r#"<?php
namespace App\Controller;

use Symfony\Component\Translation\TranslatableMessage;
use Symfony\Contracts\Translation\TranslatorInterface;
use function Symfony\Component\Translation\t;

final class DemoController
{
    public function __construct(private TranslatorInterface $translator) {}

    public function index(\ArrayObject $other, string $domain): void
    {
        $this->translator->trans('demo.title');
        $this->translator->trans('demo.title', [], 'admin');
        $this->translator->trans('user.invalid_email', domain: 'validators');
        $this->translator->trans('demo.card', [], $domain);
        $other->offsetGet('demo.title');
        new TranslatableMessage('demo.card');
        t('demo.title', [], 'admin');
    }
}
"#;

#[cfg(feature = "twig")]
const TEMPLATE_TWIG: &str = "{# 'demo.title'|trans #}
<h1>{{ 'demo.title'|trans }}</h1>
<p>{{ 'demo.title'|trans({}, 'admin') }}</p>
";

/// A workspace holding the stubs and `files`, every one of them open.
async fn workspace(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let all: Vec<(&str, &str)> = STUBS.iter().chain(files).copied().collect();
    let (backend, dir) = create_psr4_workspace(COMPOSER, &all);
    for (path, content) in files {
        let language = if path.ends_with(".php") {
            "php"
        } else if path.ends_with(".xlf") {
            "xml"
        } else if path.ends_with(".twig") {
            "twig"
        } else {
            "yaml"
        };
        open_document(&backend, &uri_for(&dir, path), language, content).await;
    }
    (backend, dir)
}

/// The catalogues every test translates against.
const CATALOGUES: &[(&str, &str)] = &[
    ("translations/messages.en.yaml", MESSAGES_YAML),
    ("translations/messages.fr.yaml", MESSAGES_YAML),
    ("translations/admin.en.yaml", ADMIN_YAML),
    ("translations/validators.en.xlf", VALIDATORS_XLF),
];

async fn workspace_with_catalogues(files: &[(&str, &str)]) -> (Backend, tempfile::TempDir) {
    let all: Vec<(&str, &str)> = CATALOGUES.iter().chain(files).copied().collect();
    workspace(&all).await
}

async fn definitions(backend: &Backend, uri: &Uri, position: Position) -> Vec<(Uri, u32)> {
    let response = backend
        .goto_definition(DefinitionParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
        })
        .await
        .unwrap();
    let locations = match response {
        None => Vec::new(),
        Some(DefinitionResponse::Definition(Definition::Location(location))) => vec![location],
        Some(DefinitionResponse::Definition(Definition::LocationList(locations))) => locations,
        Some(DefinitionResponse::DefinitionLinkList(_)) => panic!("unexpected location links"),
    };
    sorted(
        locations
            .into_iter()
            .map(|location| (location.uri, location.range.start.line))
            .collect(),
    )
}

#[cfg(feature = "twig")]
async fn references(backend: &Backend, uri: &Uri, position: Position) -> Vec<(Uri, u32)> {
    let found: Vec<(Uri, u32)> = backend
        .references(ReferenceParams {
            text_document_position_params: TextDocumentPositionParams {
                text_document: TextDocumentIdentifier { uri: uri.clone() },
                position,
            },
            work_done_progress_params: WorkDoneProgressParams::default(),
            partial_result_params: PartialResultParams::default(),
            context: ReferenceContext {
                include_declaration: true,
            },
        })
        .await
        .unwrap()
        .unwrap_or_default()
        .into_iter()
        .map(|location| (location.uri, location.range.start.line))
        .collect();
    sorted(found)
}

fn sorted(mut locations: Vec<(Uri, u32)>) -> Vec<(Uri, u32)> {
    locations.sort();
    locations
}

#[tokio::test]
async fn a_translated_key_goes_to_its_entry_in_every_locale_of_its_domain() {
    let (backend, dir) =
        workspace_with_catalogues(&[("src/Controller/DemoController.php", CONTROLLER_PHP)]).await;
    let controller = uri_for(&dir, "src/Controller/DemoController.php");
    let messages_en = uri_for(&dir, "translations/messages.en.yaml");
    let messages_fr = uri_for(&dir, "translations/messages.fr.yaml");
    let admin = uri_for(&dir, "translations/admin.en.yaml");
    let validators = uri_for(&dir, "translations/validators.en.xlf");

    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "trans('demo.title')", 8),
    )
    .await;
    assert_eq!(
        found,
        sorted(vec![(messages_en.clone(), 1), (messages_fr.clone(), 1)])
    );

    // The same key in another domain is another key.
    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "trans('demo.title', [], 'admin')", 8),
    )
    .await;
    assert_eq!(found, vec![(admin.clone(), 1)]);

    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "trans('user.invalid_email'", 8),
    )
    .await;
    assert_eq!(found, vec![(validators.clone(), 4)]);

    // A domain goes to the catalogues named after it.
    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "domain: 'validators'", 10),
    )
    .await;
    assert_eq!(found, vec![(validators.clone(), 0)]);

    // A translatable message and `t()` name keys without a translator.
    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "TranslatableMessage('demo.card')", 22),
    )
    .await;
    assert_eq!(
        found,
        sorted(vec![(messages_en.clone(), 2), (messages_fr.clone(), 2)])
    );
    let found = definitions(
        &backend,
        &controller,
        position_in(CONTROLLER_PHP, "t('demo.title', [], 'admin')", 4),
    )
    .await;
    assert_eq!(found, vec![(admin.clone(), 1)]);

    // Neither a domain that is not a literal, nor a receiver that is not a
    // translator, says where a key is.
    for needle in ["trans('demo.card', [], $domain)", "offsetGet('demo.title')"] {
        let inside = needle.find('\'').unwrap() + 2;
        let found = definitions(
            &backend,
            &controller,
            position_in(CONTROLLER_PHP, needle, inside),
        )
        .await;
        assert!(found.is_empty(), "{needle}: {found:?}");
    }
}

#[cfg(feature = "twig")]
#[tokio::test]
async fn references_reach_catalogues_php_and_twig_in_one_domain() {
    let (backend, dir) = workspace_with_catalogues(&[
        ("src/Controller/DemoController.php", CONTROLLER_PHP),
        ("templates/demo.html.twig", TEMPLATE_TWIG),
    ])
    .await;
    let controller = uri_for(&dir, "src/Controller/DemoController.php");
    let twig = uri_for(&dir, "templates/demo.html.twig");
    let messages_en = uri_for(&dir, "translations/messages.en.yaml");
    let messages_fr = uri_for(&dir, "translations/messages.fr.yaml");
    let admin = uri_for(&dir, "translations/admin.en.yaml");

    let found = references(
        &backend,
        &messages_en,
        position_in(MESSAGES_YAML, "title", 1),
    )
    .await;
    assert_eq!(
        found,
        sorted(vec![
            (controller.clone(), 13),
            (twig.clone(), 1),
            (messages_en.clone(), 1),
            (messages_fr.clone(), 1),
        ])
    );

    let found = references(
        &backend,
        &twig,
        position_in(TEMPLATE_TWIG, "'demo.title'|trans({}", 2),
    )
    .await;
    assert_eq!(
        found,
        sorted(vec![
            (controller.clone(), 14),
            (controller.clone(), 19),
            (twig.clone(), 2),
            (admin.clone(), 1),
        ])
    );
}

#[tokio::test]
async fn translation_hover_names_the_domain_and_the_catalogue() {
    let (backend, dir) =
        workspace_with_catalogues(&[("src/Controller/DemoController.php", CONTROLLER_PHP)]).await;
    let controller = uri_for(&dir, "src/Controller/DemoController.php");

    let hover = hover_on(
        &backend,
        &controller,
        CONTROLLER_PHP,
        "demo.title', [], 'admin'",
    )
    .await;
    assert!(hover.contains("**Translation** `demo.title`"), "{hover}");
    assert!(hover.contains("Domain `admin`"), "{hover}");
    assert!(hover.contains("translations/admin.en.yaml"), "{hover}");
}

#[cfg(feature = "twig")]
#[tokio::test]
async fn keys_complete_from_their_domain_in_php_and_twig() {
    let consumer = r#"<?php
use Symfony\Contracts\Translation\TranslatorInterface;

function label(TranslatorInterface $translator, \ArrayObject $other): void {
    $translator->trans('demo.');
    $translator->trans('demo.', [], 'admin');
    $translator->trans('x', [], 'a');
    $other->offsetGet('demo.');
}
"#;
    let twig = "{{ 'demo.'|trans }}\n";
    let (backend, dir) = workspace_with_catalogues(&[
        ("src/consumer.php", consumer),
        ("templates/label.html.twig", twig),
    ])
    .await;
    let consumer_uri = uri_for(&dir, "src/consumer.php");
    let twig_uri = uri_for(&dir, "templates/label.html.twig");

    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('demo.')", 12),
    )
    .await;
    assert_eq!(
        labels,
        vec!["demo.card".to_string(), "demo.title".to_string()]
    );

    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('demo.', [], 'admin')", 12),
    )
    .await;
    assert_eq!(labels, vec!["demo.title".to_string()]);

    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "[], 'a')", 6),
    )
    .await;
    assert_eq!(labels, vec!["admin".to_string()]);

    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "offsetGet('demo.')", 15),
    )
    .await;
    assert!(!labels.contains(&"demo.title".to_string()), "{labels:?}");

    let labels = completion_labels(&backend, &twig_uri, position_in(twig, "'demo.'", 6)).await;
    assert_eq!(
        labels,
        vec!["demo.card".to_string(), "demo.title".to_string()]
    );
}

/// An installed `symfony/validator`, which ships the `validators` domain.
const VENDOR: &[(&str, &str)] = &[
    (
        "vendor/composer/installed.json",
        r#"{"packages": [{"name": "symfony/validator", "install-path": "../symfony/validator"}]}"#,
    ),
    (
        "vendor/symfony/validator/Resources/translations/validators.en.xlf",
        VALIDATORS_XLF,
    ),
];

/// The `invalid_symfony_translation` messages a slow-diagnostics pass
/// reports for `content`, sorted.
fn translation_problems(backend: &Backend, uri: &Uri, content: &str) -> Vec<String> {
    let mut diagnostics = Vec::new();
    backend.collect_slow_diagnostics(uri.as_str(), content, &mut diagnostics);
    let mut problems: Vec<String> = diagnostics
        .iter()
        .filter(|diagnostic| {
            matches!(
                &diagnostic.code,
                Some(Code::String(code)) if code == "invalid_symfony_translation"
            )
        })
        .map(|diagnostic| message_text(&diagnostic.message).to_string())
        .collect();
    problems.sort();
    problems
}

const CHECKED_PHP: &str = r#"<?php
namespace App\Controller;

use Symfony\Component\Translation\TranslatableMessage;
use Symfony\Contracts\Translation\TranslatorInterface;

final class CheckController
{
    public function __construct(private TranslatorInterface $translator) {}

    public function index(\ArrayObject $other, string $domain): void
    {
        $this->translator->trans('demo.title');
        $this->translator->trans('demo.titel');
        $this->translator->trans('demo.card', [], 'admin');
        $this->translator->trans('Save');
        $this->translator->trans('demo');
        $this->translator->trans('user.missing', domain: 'validators');
        $this->translator->trans('shop.cart', [], 'shop');
        $this->translator->trans('demo.missing', [], $domain);
        $other->offsetGet('demo.missing');
        new TranslatableMessage('demo.cards');
    }
}
"#;

#[tokio::test]
async fn keys_no_catalogue_declares_are_reported() {
    let files: Vec<(&str, &str)> = VENDOR
        .iter()
        .copied()
        .chain([("src/Controller/CheckController.php", CHECKED_PHP)])
        .collect();
    let (backend, dir) = workspace_with_catalogues(&files).await;
    let uri = uri_for(&dir, "src/Controller/CheckController.php");

    // `Save` and `demo` read as messages that are their own translation, an
    // installed package ships `validators`, the project declares nothing in
    // `shop`, and a domain that is not a literal is unknown.
    assert_eq!(
        translation_problems(&backend, &uri, CHECKED_PHP),
        vec![
            "Unknown translation key 'demo.card' in domain 'admin'".to_string(),
            "Unknown translation key 'demo.cards' in domain 'messages'".to_string(),
            "Unknown translation key 'demo.titel' in domain 'messages'".to_string(),
        ]
    );
}

#[tokio::test]
async fn keys_are_not_judged_without_installed_packages() {
    let (backend, dir) =
        workspace_with_catalogues(&[("src/Controller/CheckController.php", CHECKED_PHP)]).await;
    let uri = uri_for(&dir, "src/Controller/CheckController.php");

    assert!(translation_problems(&backend, &uri, CHECKED_PHP).is_empty());
}

#[tokio::test]
async fn a_domain_with_a_catalogue_that_is_not_read_is_not_judged() {
    let files: Vec<(&str, &str)> = VENDOR
        .iter()
        .copied()
        .chain([
            (
                "translations/messages.de.php",
                "<?php\nreturn ['demo.titel' => 'Demo'];\n",
            ),
            ("src/Controller/CheckController.php", CHECKED_PHP),
        ])
        .collect();
    let (backend, dir) = workspace_with_catalogues(&files).await;
    let uri = uri_for(&dir, "src/Controller/CheckController.php");

    assert_eq!(
        translation_problems(&backend, &uri, CHECKED_PHP),
        vec!["Unknown translation key 'demo.card' in domain 'admin'".to_string()]
    );
}

#[tokio::test]
async fn only_the_directories_the_translator_loads_tell_which_domains_are_judged() {
    let files: Vec<(&str, &str)> = VENDOR
        .iter()
        .copied()
        .chain([
            (
                "config/packages/translation.yaml",
                "framework:\n    translator:\n        default_path: '%kernel.project_dir%/assets/translations'\n",
            ),
            // A catalogue the translator does not load, which leaves
            // `messages` to the PHP catalogue it does.
            ("public/build/translations/messages.en.yaml", MESSAGES_YAML),
            (
                "assets/translations/messages+intl-icu.cs.php",
                "<?php\nreturn ['demo' => ['titel' => 'Demo']];\n",
            ),
            ("assets/translations/admin.en.yaml", ADMIN_YAML),
            ("src/Controller/CheckController.php", CHECKED_PHP),
        ])
        .collect();
    let (backend, dir) = workspace(&files).await;
    let uri = uri_for(&dir, "src/Controller/CheckController.php");

    assert_eq!(
        translation_problems(&backend, &uri, CHECKED_PHP),
        vec!["Unknown translation key 'demo.card' in domain 'admin'".to_string()]
    );
}

/// An installed bundle that ships its catalogues in two places and in
/// several locales.
const BUNDLE: &[(&str, &str)] = &[
    (
        "vendor/composer/installed.json",
        r#"{ "packages": [ {
    "name": "acme/shop-bundle",
    "install-path": "../acme/shop-bundle",
    "autoload": { "psr-4": { "Acme\\ShopBundle\\": "src/" } }
} ] }"#,
    ),
    (
        "vendor/acme/shop-bundle/src/AcmeShopBundle.php",
        "<?php\nnamespace Acme\\ShopBundle;\nfinal class AcmeShopBundle {}\n",
    ),
    (
        "vendor/acme/shop-bundle/translations/messages.en.yaml",
        "shop:\n    cart: Cart\n    checkout: Checkout\ndemo:\n    title: Shop demo\n",
    ),
    (
        "vendor/acme/shop-bundle/translations/messages.fr.yaml",
        "shop:\n    panier: Panier\n",
    ),
    (
        "vendor/acme/shop-bundle/src/Resources/translations/flashes.de.yaml",
        "shop:\n    saved: Gespeichert\n",
    ),
];

#[cfg(feature = "twig")]
#[tokio::test]
async fn a_bundles_catalogues_declare_keys_the_project_does_not() {
    let consumer = r#"<?php
use Symfony\Contracts\Translation\TranslatorInterface;

function label(TranslatorInterface $translator): void {
    $translator->trans('shop.');
    $translator->trans('shop.cart');
    $translator->trans('demo.title');
    $translator->trans('shop.saved', [], 'flashes');
}
"#;
    let dir = tempfile::tempdir().unwrap();
    let files: Vec<(&str, &str)> = STUBS
        .iter()
        .chain(BUNDLE)
        .copied()
        .chain([
            ("composer.json", COMPOSER),
            ("translations/messages.en.yaml", MESSAGES_YAML),
            ("src/consumer.php", consumer),
        ])
        .collect();
    for (path, content) in &files {
        let full = dir.path().join(path);
        std::fs::create_dir_all(full.parent().unwrap()).unwrap();
        std::fs::write(&full, content).unwrap();
    }
    let backend = Backend::new_test();
    crate::common::initialize_with_options(&backend, dir.path(), None).await;
    let consumer_uri = uri_for(&dir, "src/consumer.php");
    open_document(&backend, &consumer_uri, "php", consumer).await;
    let project_messages = uri_for(&dir, "translations/messages.en.yaml");
    open_document(&backend, &project_messages, "yaml", MESSAGES_YAML).await;
    let installed = |path: &str| {
        Uri::from_file_path(dunce::canonicalize(dir.path().join(path)).unwrap()).unwrap()
    };
    let bundle_messages = installed("vendor/acme/shop-bundle/translations/messages.en.yaml");
    let bundle_flashes =
        installed("vendor/acme/shop-bundle/src/Resources/translations/flashes.de.yaml");

    // Only the English catalogue of a domain shipped in several locales is
    // read, so the French one's key is not offered.
    let labels = completion_labels(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('shop.')", 12),
    )
    .await;
    assert_eq!(
        labels,
        vec!["shop.cart".to_string(), "shop.checkout".to_string()]
    );

    let found = definitions(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('shop.cart')", 8),
    )
    .await;
    assert_eq!(found, vec![(bundle_messages.clone(), 1)]);

    // A domain shipped in one locale is read in that one.
    let found = definitions(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('shop.saved'", 8),
    )
    .await;
    assert_eq!(found, vec![(bundle_flashes.clone(), 1)]);
    let found = definitions(
        &backend,
        &consumer_uri,
        position_in(consumer, "'flashes'", 2),
    )
    .await;
    assert_eq!(found, vec![(bundle_flashes, 0)]);

    // The project's own entry overrides the bundle's.
    let found = definitions(
        &backend,
        &consumer_uri,
        position_in(consumer, "trans('demo.title')", 8),
    )
    .await;
    assert_eq!(found, vec![(project_messages, 1)]);

    let hover = hover_on(&backend, &consumer_uri, consumer, "shop.cart").await;
    assert!(
        hover.contains("vendor/acme/shop-bundle/translations/messages.en.yaml"),
        "{hover}"
    );
}
